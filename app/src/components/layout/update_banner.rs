use std::time::Duration;

use leptos::prelude::*;
use model::update::{
    STARTUP_UPDATE_DELAY_MS, UpdatePhase, is_windows_user_agent, localized_update_notes,
};
use web_sys::window;

use crate::common::update_store::UpdateStore;
use crate::components::layout::update_icons::{
    BADGE_ICON, CheckIcon, DownloadIcon, RefreshIcon,
};
use crate::i18n::*;

const ICON_BADGE: &str = "flex h-8 w-8 shrink-0 items-center justify-center rounded-lg";
const NOTE_TEXT: &str = "w-full pl-11 text-xs leading-relaxed text-ink-muted";
const PRIMARY_BUTTON: &str = "h-8 rounded-lg bg-primary px-4 text-sm font-semibold text-primary-ink
    cursor-pointer transition-all duration-150 hover:bg-primary-hover hover:scale-105 active:scale-95";
const SECONDARY_BUTTON: &str = "h-8 rounded-lg px-3 text-sm font-semibold text-ink-muted
    cursor-pointer transition-all duration-150 hover:bg-row-hover hover:text-ink hover:scale-105
    active:scale-95";

/// Windows hands the install to an external installer that closes the app and relaunches it, so
/// there the banner must not offer its own restart.
fn on_windows() -> bool {
    window()
        .map(|window| window.navigator())
        .and_then(|navigator| navigator.user_agent().ok())
        .is_some_and(|agent| is_windows_user_agent(&agent))
}

/// Reports the release the desktop shell announced. It also owns the update store, so the navbar
/// button and this banner follow the same lifecycle.
#[component]
pub fn UpdateBanner() -> impl IntoView {
    let i18n = use_i18n();
    let store = UpdateStore::new();
    provide_context(store);

    // The startup check waits for the first paint and never announces anything by itself.
    if store.is_supported() {
        let startup = store;
        set_timeout(
            move || startup.check(false),
            Duration::from_millis(STARTUP_UPDATE_DELAY_MS as u64),
        );
    }

    let state = store.signal();
    let windows = on_windows();

    let phase = move || state.get().phase;
    let available = move || phase() == UpdatePhase::Available;
    let installed = move || phase() == UpdatePhase::Ready;

    let badge_class = move || {
        let classes = ICON_BADGE.to_owned();
        if installed() {
            format!("{classes} bg-primary text-primary-ink")
        } else {
            format!("{classes} bg-surface-alt text-ink-muted")
        }
    };

    let badge_icon = move || {
        if installed() {
            view! { <CheckIcon class=BADGE_ICON /> }.into_any()
        } else if available() {
            view! { <DownloadIcon class=BADGE_ICON /> }.into_any()
        } else {
            view! { <RefreshIcon class=BADGE_ICON spinning=true /> }.into_any()
        }
    };

    // The manifest carries the notes in both languages: the banner follows the interface
    // language and falls back to `notes` when a localized text is missing.
    let notes = move || {
        let state = state.get();
        localized_update_notes(
            state.notes_i18n.as_ref(),
            state.notes.as_deref(),
            &i18n.get_locale().to_string(),
        )
    };

    let label = move || {
        let state = state.get();
        let version = state.version.clone().unwrap_or_default();

        match state.phase {
            UpdatePhase::Downloading => t_display!(
                i18n,
                update_downloading_msg,
                version = version.clone(),
                percent = state.percent
            )
            .to_string(),
            UpdatePhase::Installing => {
                t_display!(i18n, update_installing_msg, version = version.clone()).to_string()
            }
            UpdatePhase::Ready => {
                t_display!(i18n, update_ready_msg, version = version.clone()).to_string()
            }
            _ => t_display!(i18n, update_available_msg, version = version).to_string(),
        }
    };

    let actions = move || match phase() {
        UpdatePhase::Available => Some(view! {
            <button type="button" class=PRIMARY_BUTTON on:click=move |_| store.install()>
                {t!(i18n, update_install_btn)}
            </button>
            <button type="button" class=SECONDARY_BUTTON on:click=move |_| store.dismiss()>
                {t!(i18n, update_dismiss_btn)}
            </button>
        }
        .into_any()),
        UpdatePhase::Ready => Some(view! {
            <button type="button" class=PRIMARY_BUTTON on:click=move |_| store.restart()>
                {t!(i18n, update_restart_btn)}
            </button>
            <button type="button" class=SECONDARY_BUTTON on:click=move |_| store.clear()>
                {t!(i18n, update_later_btn)}
            </button>
        }
        .into_any()),
        _ => None,
    };

    view! {
        // A check in progress is carried by the navbar spinner, so the banner appears only once
        // there is something to act on.
        <Show when=move || !matches!(phase(), UpdatePhase::Idle | UpdatePhase::Checking)>
            <div class="fade-in shrink-0 border-b border-line bg-surface px-5 py-2.5"
                role="status"
                aria-live="polite"
            >
                <div class="mx-auto flex w-full max-w-5xl flex-wrap items-center gap-3">
                    <span class=badge_class>{badge_icon}</span>

                    <span class="min-w-0 flex-1 text-sm font-semibold text-ink">{label}</span>

                    <Show when=move || available() && notes().is_some()>
                        <span class=format!("{NOTE_TEXT} line-clamp-3")>
                            {move || notes().unwrap_or_default()}
                        </span>
                    </Show>

                    <Show when=move || windows && phase() == UpdatePhase::Installing>
                        <span class=NOTE_TEXT>{t!(i18n, update_windows_hint)}</span>
                    </Show>

                    <Show when=move || installed() && !windows>
                        <span class=NOTE_TEXT>{t!(i18n, update_ready_hint)}</span>
                    </Show>

                    <Show when=move || phase() == UpdatePhase::Downloading>
                        <div class="h-1 w-full overflow-hidden rounded-full bg-surface-alt"
                            role="progressbar"
                            aria-valuenow=move || state.get().percent.to_string()
                            aria-valuemin="0"
                            aria-valuemax="100"
                        >
                            <div class="h-full rounded-full bg-primary"
                                style:width=move || format!("{}%", state.get().percent)
                            ></div>
                        </div>
                    </Show>

                    {actions}
                </div>
            </div>
        </Show>
    }
}
