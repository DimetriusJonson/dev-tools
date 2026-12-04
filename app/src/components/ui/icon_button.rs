use leptos::ev::MouseEvent;
use leptos::prelude::*;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum IconButtonColor {
    #[default]
    /// A quiet action: nothing but the icon, which gains the row's background on hover.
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
    /// The size of a control that stands alone, e.g. the swap of the compare page.
    Lg,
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
    /// Extra classes, for the few places a button of this shape needs more than the recipe.
    #[prop(optional)]
    class_name: String,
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
                    IconButtonSize::Lg => "h-12 w-12",
                };
                let colors = match color.get() {
                    IconButtonColor::Plain => "text-ink-faint hover:bg-row-hover hover:text-ink",
                    IconButtonColor::Accent => "bg-primary text-primary-ink hover:bg-primary-hover",
                    IconButtonColor::Light => "bg-secondary text-secondary-ink hover:bg-secondary-hover",
                    IconButtonColor::Danger => "bg-red-800 text-white hover:bg-red-700",
                };
                let motion = if disabled.get() {
                    "cursor-not-allowed opacity-60"
                } else {
                    "cursor-pointer hover:scale-110 active:scale-95"
                };
                format!(
                    "{} shrink-0 rounded-md flex items-center justify-center transition-all duration-150 \
                    focus-visible:ring-2 focus-visible:ring-focus focus-visible:outline-none \
                    [&_svg]:h-[19px] [&_svg]:w-[19px] {} {} {}",
                    box_size, colors, motion, class_name,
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
