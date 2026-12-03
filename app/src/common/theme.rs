use std::str::FromStr;

use crate::common::local_store::{get_local_store_value, set_local_store_value};
use leptos::prelude::*;
use web_sys::wasm_bindgen::JsCast;
use web_sys::wasm_bindgen::prelude::Closure;
use web_sys::{HtmlElement, MediaQueryListEvent};

const THEME_STORAGE_KEY: &str = "devtools.theme";
const DARK_MEDIA_QUERY: &str = "(prefers-color-scheme: dark)";
const DARK_CLASS: &str = "dark";

const SYSTEM_VALUE: &str = "system";
const DARK_VALUE: &str = "dark";
const LIGHT_VALUE: &str = "light";

/// What the user asked for: follow the OS, or force one palette.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

impl ThemeMode {
    /// The next mode of the cycle used by the switch button.
    pub fn next(self) -> Self {
        match self {
            ThemeMode::System => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::System,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ThemeMode::System => SYSTEM_VALUE,
            ThemeMode::Dark => DARK_VALUE,
            ThemeMode::Light => LIGHT_VALUE,
        }
    }
}

impl FromStr for ThemeMode {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            SYSTEM_VALUE => Ok(ThemeMode::System),
            DARK_VALUE => Ok(ThemeMode::Dark),
            LIGHT_VALUE => Ok(ThemeMode::Light),
            _ => Err(()),
        }
    }
}

/// The palette actually applied to the document.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResolvedTheme {
    Dark,
    Light,
}

impl ResolvedTheme {
    pub fn is_dark(self) -> bool {
        self == ResolvedTheme::Dark
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ResolvedTheme::Dark => DARK_VALUE,
            ResolvedTheme::Light => LIGHT_VALUE,
        }
    }
}

/// Reactive theme: the stored preference, the palette it resolves to, and the
/// `dark` class that Tailwind's `dark:` variants key off.
#[derive(Clone, Copy)]
pub struct ThemeStore {
    mode: RwSignal<ThemeMode>,
    resolved: Signal<ResolvedTheme>,
}

impl ThemeStore {
    pub fn new() -> Self {
        let mode = RwSignal::new(load_theme_mode());
        let prefers_dark = prefers_dark_signal();

        let resolved = Signal::derive(move || match mode.get() {
            ThemeMode::Dark => ResolvedTheme::Dark,
            ThemeMode::Light => ResolvedTheme::Light,
            ThemeMode::System => {
                if prefers_dark.get() {
                    ResolvedTheme::Dark
                } else {
                    ResolvedTheme::Light
                }
            }
        });

        Effect::new(move || apply_theme(resolved.get()));

        Self { mode, resolved }
    }

    pub fn mode(&self) -> Signal<ThemeMode> {
        self.mode.into()
    }

    /// The palette currently applied to the document.
    pub fn resolved(&self) -> Signal<ResolvedTheme> {
        self.resolved
    }

    pub fn set_mode(&self, mode: ThemeMode) {
        self.mode.set(mode);
        set_local_store_value(THEME_STORAGE_KEY, mode.as_str());
    }

    pub fn cycle_mode(&self) {
        self.set_mode(self.mode.get_untracked().next());
    }
}

pub fn use_theme() -> ThemeStore {
    expect_context::<ThemeStore>()
}

fn load_theme_mode() -> ThemeMode {
    get_local_store_value(THEME_STORAGE_KEY, SYSTEM_VALUE.to_owned())
        .parse()
        .unwrap_or(ThemeMode::System)
}

/// `true` while the OS asks for a dark palette; kept up to date across changes.
fn prefers_dark_signal() -> Signal<bool> {
    let (prefers_dark, set_prefers_dark) = signal(prefers_dark_untracked());

    // The store lives as long as the document, so the listener is never removed.
    Effect::new(move |_| {
        let Some(media) = dark_media_query() else { return };

        let on_change = Closure::wrap(Box::new(move |_event: MediaQueryListEvent| {
            set_prefers_dark.set(prefers_dark_untracked());
        }) as Box<dyn FnMut(MediaQueryListEvent)>);

        if media
            .add_event_listener_with_callback("change", on_change.as_ref().unchecked_ref())
            .is_err()
        {
            return;
        }

        on_change.forget();
    });

    prefers_dark.into()
}

fn dark_media_query() -> Option<web_sys::MediaQueryList> {
    web_sys::window()?.match_media(DARK_MEDIA_QUERY).ok()?
}

fn prefers_dark_untracked() -> bool {
    dark_media_query().map(|media| media.matches()).unwrap_or(true)
}

fn apply_theme(theme: ResolvedTheme) {
    let Some(element) = gloo_utils::document().document_element() else { return };

    let root = element.unchecked_ref::<HtmlElement>();
    root.class_list().toggle_with_force(DARK_CLASS, theme.is_dark()).unwrap_or(false);
    root.set_attribute("data-theme", theme.as_str()).unwrap_or(());
}
