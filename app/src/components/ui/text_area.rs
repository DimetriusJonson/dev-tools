use leptos::prelude::*;

pub const TEXTAREA_BORDER_CLASSES: &str = "rounded-lg border border-line shadow-panel ";

#[component]
pub fn TextArea(
    name: String,
    #[prop(optional)] class_name: String,
    value: ReadSignal<String>,
    set_value: WriteSignal<String>,
    #[prop(optional)] rows: String,
    #[prop(optional)] cols: String,
    placeholder: impl Fn() -> String + Send + Sync + 'static,
    #[prop(into)] on_change: Callback<String>,
) -> impl IntoView {
    let placeholder_memo = Memo::new(move |_| placeholder());

    view! {
        <textarea
            class=format!("{} textblock px-1 md:px-4 py-2
        outline-none
        focus-visible:ring-2
        text-ink-muted

        hover:border-primary

        bg-surface
        focus:ring-focus
        focus:border-focus
        active:ring-focus
        active:border-focus
        focus:outline-focus-outline

        transition-[background-color,border-color,box-shadow,color]
        duration-150

        disabled:text-weak
        disabled:bg-surface-disabled
        disabled:border-line
        {}", TEXTAREA_BORDER_CLASSES, class_name)
            rows=rows
            cols=cols
            name=name
            placeholder=placeholder_memo
            bind:value=(value, set_value)
            on:change=move |ev| {
                let val = event_target_value(&ev);
                on_change.run(val)
            }
        ></textarea>
    }
}
