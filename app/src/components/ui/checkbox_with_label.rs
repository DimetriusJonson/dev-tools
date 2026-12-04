use leptos::prelude::*;

pub type SelectOption = (Option<String>, String);

#[component]
pub fn CheckboxWithLabel(
    name: String,
    label: impl Fn() -> String + Send + Sync + 'static,
    value: RwSignal<bool>,
    #[prop(optional)] class_name: String,
    #[prop(optional)] title: Option<Box<dyn Fn() -> String + Send + Sync + 'static>>,
) -> impl IntoView {
    view! {
        // The native box is hidden and redrawn from the palette, so its border, fill and tick
        // follow the theme. `peer-*` variants read the hidden input's state, so nothing here
        // re-renders when the box is toggled.
        <label class={format!("group flex cursor-pointer items-center gap-3 {}", class_name)}>
            <input class="peer sr-only"
            id={name.to_owned()}
            type="checkbox"
            bind:value=value
            prop:checked=value.read_only()
            name={name.to_owned()}
            title=title
            />
            <span class="flex h-8 w-8 shrink-0 items-center justify-center rounded-[10px] border-2 border-line-strong bg-transparent text-transparent
                transition-all duration-150
                group-hover:border-primary
                peer-checked:border-primary peer-checked:bg-primary peer-checked:text-primary-ink
                peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 peer-focus-visible:outline-focus
                peer-disabled:cursor-not-allowed peer-disabled:opacity-60">
                <svg class="pointer-events-none h-[18px] w-[18px]" viewBox="0 0 24 24" fill="none" stroke="currentColor"
                    stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                >
                    <path d="M20 6 9 17l-5-5"></path>
                </svg>
            </span>
            <span class="text-[15px] font-semibold text-ink peer-disabled:cursor-not-allowed peer-disabled:text-weak">{label}</span>
        </label>
    }
}
