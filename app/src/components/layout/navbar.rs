use crate::i18n::*;
use crate::{
    common::ui_utils::is_dev_tools_site,
    common::update_store::UpdateStore,
    components::layout::language_selector::LanguageSelector,
    components::layout::theme_switch::ThemeSwitch,
    components::layout::update_icons::{NAV_ICON, DownloadIcon, RefreshIcon},
};
use leptos::prelude::*;
use leptos_router::hooks::use_location;

use crate::components::ui::button_link::{
    ButtonIconLink, ButtonIconLinkColor, ButtonLink, ButtonLinkColor, ButtonLinkTextSize,
    ButtonLinkWidth,
};
use crate::components::ui::select_input::SelectVariant;

/// The round shape of the icon links beside it; the button only answers, so it never navigates.
const UPDATE_BUTTON_CLASSES: &str = "rounded-full cursor-pointer flex items-center justify-center
    w-11 h-11 bg-nav-active text-nav-ink transition-all duration-150 hover:scale-105 active:scale-95
    disabled:cursor-default disabled:opacity-60 disabled:hover:scale-100";

#[component]
pub fn Navbar() -> impl IntoView {
    let i18n = use_i18n();
    let location = use_location();
    let update = use_context::<UpdateStore>();
    let dev_tools_site = RwSignal::new(false);
    let _ = Effect::new(move || {
        dev_tools_site.set(is_dev_tools_site());
    });

    view! {
        <header class="relative z-20 flex h-[76px] shrink-0 items-center gap-4 bg-nav px-5 shadow-nav">
            <nav class="flex min-w-0 flex-1 items-center gap-3 overflow-x-auto overflow-y-hidden py-1">
                <ButtonLink label=move || "XML".to_owned() href="/".to_owned() button_width=ButtonLinkWidth::Auto
                    color=move || nav_button_color(location.pathname.get(), "/") />
                <ButtonLink label=move || "JSON".to_owned() href="/json".to_owned() button_width=ButtonLinkWidth::Auto
                    color=move || nav_button_color(location.pathname.get(), "/json") />
                <ButtonLink label=move || "URL".to_owned() href="/urlEncoder".to_owned() button_width=ButtonLinkWidth::Auto
                    color=move || nav_button_color(location.pathname.get(), "/urlEncoder") />
                <ButtonLink label=move || t_display!(i18n, compare_btn_label).to_string() href="/compare".to_owned() button_width=ButtonLinkWidth::Auto
                    color=move || nav_button_color(location.pathname.get(), "/compare") />
                <ButtonLink label=move || t_display!(i18n, share_file_btn_label).to_string() href="/share_file".to_owned() button_width=ButtonLinkWidth::Auto
                    color=move || nav_button_color(location.pathname.get(), "/share_file") />
                <ButtonLink class_name="hidden md:block".to_owned() label=move || t_display!(i18n, rest_client_btn_label).to_string() href="/rest_client".to_owned() button_width=ButtonLinkWidth::Auto
                    color=move || nav_button_color(location.pathname.get(), "/rest_client") />
                <ButtonLink class_name="hidden md:block".to_owned() label=move || t_display!(i18n, wsdl_btn_label).to_string() href="/wsdl".to_owned() button_width=ButtonLinkWidth::Auto
                    color=move || nav_button_color(location.pathname.get(), "/wsdl") />
            </nav>

            <div class="flex shrink-0 items-center gap-2.5">
                <Show when=move || dev_tools_site.get() >
                    <ButtonLink
                        class_name="hidden md:block".to_owned()
                        label=move || t_string!(i18n, standalone_download_label).to_owned()
                        title=Box::new(move || t_string!(i18n, standalone_download_title).to_owned())
                        href="https://github.com/DimetriusJonson/dev-tools/releases".to_owned() attr:target="_blank"
                        text_size=ButtonLinkTextSize::Sm
                        button_width=ButtonLinkWidth::Auto
                        color=move || ButtonLinkColor::Brown />
                </Show>
                <ButtonIconLink
                    label=move || t_display!(i18n, nav_global_vars).to_string()
                    href="/global_vars".to_owned()
                    color=move || icon_link_color(location.pathname.get(), "/global_vars")>
                    <svg class="w-5 h-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
                        stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                    >
                        <path d="M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1"></path>
                        <path d="M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1"></path>
                    </svg>
                </ButtonIconLink>
                // The desktop shell is the only build with a signed artifact to install, so the
                // button stays hidden in the browser.
                <Show when=move || update.is_some_and(|store| store.is_supported())>
                    {move || {
                        let store = update.expect("Cant get update store context!");
                        let busy = move || store.signal().get().phase.is_busy();

                        view! {
                            <button
                                type="button"
                                class=UPDATE_BUTTON_CLASSES
                                disabled=busy
                                title=move || if busy() {
                                    t_string!(i18n, update_checking_label).to_string()
                                } else {
                                    t_string!(i18n, update_check_btn_label).to_string()
                                }
                                aria-label=move || t_string!(i18n, update_check_btn_label).to_string()
                                on:click=move |_| store.check(true)
                            >
                                {move || if busy() {
                                    view! { <RefreshIcon class=NAV_ICON spinning=true /> }.into_any()
                                } else {
                                    view! { <DownloadIcon class=NAV_ICON /> }.into_any()
                                }}
                            </button>
                        }
                    }}
                </Show>
                <LanguageSelector variant=SelectVariant::OnNav />
                <ThemeSwitch />
            </div>

        </header>

    }
}

fn nav_button_color(curr_path: String, button_path: &str) -> ButtonLinkColor {
    if curr_path.as_str() == button_path { ButtonLinkColor::Black } else { ButtonLinkColor::Brown }
}

fn icon_link_color(curr_path: String, button_path: &str) -> ButtonIconLinkColor {
    if curr_path.as_str() == button_path {
        ButtonIconLinkColor::Active
    } else {
        ButtonIconLinkColor::Idle
    }
}
