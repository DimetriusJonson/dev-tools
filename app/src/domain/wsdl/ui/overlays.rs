use leptos::prelude::*;

use crate::domain::wsdl::context::WsdlContext;
use crate::i18n::*;

/// The clipboard glyph of the import button.
#[component]
fn ClipboardIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="h-4 w-4 shrink-0"
        >
            <rect x="8" y="2" width="8" height="4" rx="1"></rect>
            <path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"></path>
        </svg>
    }
}

#[component]
fn CloseIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"
            stroke-linecap="round" aria-hidden="true" class="h-4 w-4 shrink-0"
        >
            <path d="M18 6 6 18"></path>
            <path d="m6 6 12 12"></path>
        </svg>
    }
}

#[component]
fn HelpIcon() -> impl IntoView {
    view! {
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" class="h-[18px] w-[18px]"
        >
            <circle cx="12" cy="12" r="10"></circle>
            <path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"></path>
            <path d="M12 17h.01"></path>
        </svg>
    }
}

/// The buttons that read a WSDL url from the clipboard, with the help text beside them.
#[component]
pub fn WsdlImportBar(
    #[prop(into)] on_import: Callback<()>,
    #[prop(into)] on_cancel_import: Callback<()>,
) -> impl IntoView {
    let i18n = use_i18n();
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    view! {
        <div class="flex flex-col gap-2">
            <div class="flex shrink-0 items-center gap-1.5">
                <Show when=move || wsdl.importing.get()
                    fallback=move || {
                        let on_import = on_import.clone();
                        view! {
                            <button
                                type="button"
                                class="flex h-10 min-w-0 flex-1 items-center justify-center gap-2 \
                                    rounded-full bg-primary px-4 text-sm font-bold text-primary-ink \
                                    transition-all duration-150 hover:scale-[1.02] hover:bg-primary-hover \
                                    active:scale-95 focus-visible:ring-2 focus-visible:ring-focus \
                                    focus-visible:outline-none"
                                title=move || t_string!(i18n, wsdl_import).to_owned()
                                aria-label=move || t_string!(i18n, wsdl_import).to_owned()
                                on:click=move |_| on_import.run(())
                            >
                                <ClipboardIcon/>
                                <span class="min-w-0 truncate">{t_string!(i18n, wsdl_import).to_owned()}</span>
                            </button>

                            <button
                                type="button"
                                class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg \
                                    bg-secondary text-secondary-ink transition-all duration-150 \
                                    hover:scale-105 active:scale-95 focus-visible:ring-2 \
                                    focus-visible:ring-focus focus-visible:outline-none"
                                title=move || t_string!(i18n, wsdl_import_help).to_owned()
                                aria-label=move || t_string!(i18n, wsdl_import_help).to_owned()
                                aria-expanded=move || wsdl.show_help.get()
                                on:click=move |_| wsdl.show_help.set(!wsdl.show_help.get_untracked())
                            >
                                <HelpIcon/>
                            </button>
                        }
                    }>
                    <button
                        type="button"
                        class="flex h-10 min-w-0 flex-1 items-center justify-center gap-2 \
                            rounded-full bg-danger px-4 text-sm font-bold text-primary-ink \
                            transition-all duration-150 hover:scale-[1.02] active:scale-95 \
                            focus-visible:ring-2 focus-visible:ring-focus focus-visible:outline-none"
                        title=move || t_string!(i18n, wsdl_cancel_import).to_owned()
                        aria-label=move || t_string!(i18n, wsdl_cancel_import).to_owned()
                        on:click=move |_| on_cancel_import.run(())
                    >
                        <CloseIcon/>
                        <span class="min-w-0 truncate">{t_string!(i18n, wsdl_importing).to_owned()}</span>
                    </button>
                </Show>
            </div>

            <Show when=move || wsdl.show_help.get()>
                <p class="fade-in text-[12px] leading-5 text-ink-muted">
                    {t_string!(i18n, wsdl_import_help_text).to_owned()}
                </p>
            </Show>
        </div>
    }
}

/// The frame of a confirmation dialog: the page dims the rest of the screen itself.
/// `offers_keep` adds the middle answer of a re-import, which fetches again but leaves
/// the bodies the user wrote untouched; a question with nothing to keep leaves it off.
#[component]
pub fn WsdlDialog(
    message: impl Fn() -> String + Send + Sync + 'static,
    #[prop(optional)] offers_keep: bool,
    #[prop(into)] on_confirm: Callback<()>,
    #[prop(into)] on_keep: Callback<()>,
    #[prop(into)] on_cancel: Callback<()>,
) -> impl IntoView {
    let i18n = use_i18n();

    view! {
        <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
            role="dialog" aria-modal="true"
        >
            <div class="w-[420px] max-w-full rounded-xl border border-line-strong bg-surface p-4 shadow-2xl">
                <div class="flex items-start gap-3">
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                        stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                        class="mt-0.5 h-5 w-5 shrink-0 text-danger-ink"
                    >
                        <path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 10.54 22h10.92a2 2 0 0 0 1.73-3Z"></path>
                        <path d="M12 9v4"></path>
                        <path d="M12 17h.01"></path>
                    </svg>
                    <p class="text-sm leading-relaxed text-ink">{move || message()}</p>
                </div>

                <div class="mt-4 flex flex-wrap items-center gap-2">
                    <button
                        type="button"
                        class="rounded-full bg-primary px-4 py-1.5 text-xs font-bold text-primary-ink \
                            transition-all duration-150 hover:scale-105 hover:bg-primary-hover \
                            active:scale-95 focus-visible:ring-2 focus-visible:ring-focus \
                            focus-visible:outline-none"
                        on:click=move |_| on_confirm.run(())
                    >
                        {t_string!(i18n, wsdl_confirm_yes).to_owned()}
                    </button>

                    {if offers_keep {
                        view! {
                            <button
                                type="button"
                                class="rounded-full px-4 py-1.5 text-xs font-bold text-ink-muted \
                                    transition-all duration-150 hover:scale-105 hover:bg-surface-alt \
                                    active:scale-95 focus-visible:ring-2 focus-visible:ring-focus \
                                    focus-visible:outline-none"
                                on:click=move |_| on_keep.run(())
                            >
                                {t_string!(i18n, wsdl_confirm_no).to_owned()}
                            </button>
                        }
                        .into_any()
                    } else {
                        ().into_any()
                    }}

                    <button
                        type="button"
                        class="rounded-full px-4 py-1.5 text-xs font-bold text-ink-muted \
                            transition-all duration-150 hover:scale-105 hover:bg-surface-alt \
                            active:scale-95 focus-visible:ring-2 focus-visible:ring-focus \
                            focus-visible:outline-none"
                        on:click=move |_| on_cancel.run(())
                    >
                        {t_string!(i18n, wsdl_confirm_cancel).to_owned()}
                    </button>
                </div>
            </div>
        </div>
    }
}
