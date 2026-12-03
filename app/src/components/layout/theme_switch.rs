use crate::common::theme::{ThemeMode, use_theme};
use crate::i18n::*;
use leptos::{html, prelude::*};

const BUTTON_CLASSES: &str =
    "rounded-3xl cursor-pointer font-medium flex items-center justify-center
    w-10 md:w-12 h-8dvh md:h-10 bg-white dark:bg-black hover:bg-gray-100 dark:hover:bg-gray-900 text-black dark:text-gray-50 
    transition-[background-color,color] duration-294";

#[component]
pub fn ThemeSwitch(#[prop(optional)] class_name: String) -> impl IntoView {
    let i18n = use_i18n();
    let theme = use_theme();

    let button_element: NodeRef<html::Button> = NodeRef::new();

    let title_memo = Memo::new(move |_| {
        let mode_label = match theme.mode().get() {
            ThemeMode::System => t_string!(i18n, theme_mode_system_label),
            ThemeMode::Dark => t_string!(i18n, theme_mode_dark_label),
            ThemeMode::Light => t_string!(i18n, theme_mode_light_label),
        };

        format!("{} · {}", t_string!(i18n, theme_switch_title), mode_label)
    });

    view! {
        <button
            node_ref=button_element
            title=move || title_memo.get()
            aria-label=move || title_memo.get()
            class=move || format!("{} {}", BUTTON_CLASSES, class_name)
            on:click=move |_| theme.cycle_mode()
            on:mouseup=move |_| if let Some(button) = button_element.get() { button.blur().expect("Failed theme switch blur"); }
        >
            {move || theme_icon(theme.mode().get())}
        </button>
    }
}

fn theme_icon(mode: ThemeMode) -> AnyView {
    match mode {
        ThemeMode::System => view! {
            <svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                stroke-linecap="round" stroke-linejoin="round"
            >
                <path d="M4 3h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z"></path>
                <path d="M8 21h8"></path>
                <path d="M12 17v4"></path>
            </svg>
        }
        .into_any(),
        ThemeMode::Dark => view! {
            <svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                stroke-linecap="round" stroke-linejoin="round"
            >
                <path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"></path>
            </svg>
        }
        .into_any(),
        ThemeMode::Light => view! {
            <svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                stroke-linecap="round" stroke-linejoin="round"
            >
                <path d="M12 8a4 4 0 1 1 0 8 4 4 0 0 1 0-8Z"></path>
                <path d="M12 2v2"></path>
                <path d="M12 20v2"></path>
                <path d="m4.93 4.93 1.41 1.41"></path>
                <path d="m17.66 17.66 1.41 1.41"></path>
                <path d="M2 12h2"></path>
                <path d="M20 12h2"></path>
                <path d="m6.34 17.66-1.41 1.41"></path>
                <path d="m19.07 4.93-1.41 1.41"></path>
            </svg>
        }
        .into_any(),
    }
}
