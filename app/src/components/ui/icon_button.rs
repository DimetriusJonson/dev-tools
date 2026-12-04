use leptos::ev::MouseEvent;
use leptos::prelude::*;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum IconButtonColor {
    #[default]
    /// A quiet action: a bordered square that only gains the accent on hover.
    Plain,
    /// A toggled-on state, or the main action of a row.
    Accent,
    Light,
    Danger,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum IconButtonSize {
    /// The size every control of a table row shares, so the row stays on one line.
    #[default]
    Sm,
    Md,
}

/// A square button that shows only an icon. `label` is not drawn: it is the tooltip and
/// the accessible name, which is all a screen reader has to go by.
#[component]
pub fn IconButton(
    label: impl Fn() -> String + Send + Sync + 'static,
    #[prop(into, optional)] color: Signal<IconButtonColor>,
    #[prop(optional)] size: IconButtonSize,
    /// Turns the button into a toggle, so `aria-pressed` reports its state.
    #[prop(optional)]
    pressed: Option<Signal<bool>>,
    #[prop(into, optional)] disabled: Option<Signal<bool>>,
    #[prop(optional)] on_click: Option<Callback<MouseEvent>>,
    children: Children,
) -> impl IntoView {
    let label_memo = Memo::new(move |_| label());
    let disabled = disabled.unwrap_or_else(|| Signal::derive(|| false));

    view! {
        <button
            type="button"
            class=move || {
                let box_size = match size {
                    IconButtonSize::Sm => "h-8 w-8",
                    IconButtonSize::Md => "h-10 w-10",
                };
                let colors = match color.get() {
                    IconButtonColor::Plain => {
                        "border-gray-300 dark:border-gray-700 text-weak hover:border-primary hover:text-primary"
                    }
                    IconButtonColor::Accent => "border-primary bg-primary text-black",
                    IconButtonColor::Light => {
                        "border-gray-300 dark:border-gray-700 bg-gray-200 text-black hover:bg-gray-300 dark:bg-dark-bg dark:text-gray-50 dark:hover:bg-gray-800"
                    }
                    IconButtonColor::Danger => {
                        "border-red-800 bg-red-800 text-white hover:bg-red-800/80"
                    }
                };
                format!(
                    "{} shrink-0 rounded-lg border flex items-center justify-center transition-colors [&_svg]:h-4 [&_svg]:w-4 {} {}",
                    box_size,
                    colors,
                    if disabled.get() { "cursor-not-allowed opacity-60" } else { "cursor-pointer" },
                )
            }
            title=move || label_memo.get()
            aria-label=move || label_memo.get()
            aria-pressed=pressed.map(|pressed| move || pressed.get().to_string())
            disabled=move || disabled.get()
            on:click=move |event| {
                if let Some(on_click) = on_click {
                    on_click.run(event);
                }
            }
        >
            <span class="pointer-events-none flex items-center justify-center" aria-hidden="true">
                {children()}
            </span>
        </button>
    }
}
