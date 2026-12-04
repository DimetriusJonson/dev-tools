use leptos::prelude::*;

#[component]
pub fn RequestPopupMenu(
    #[prop(optional)] class_name: String,
    items: impl Fn() -> Vec<(&'static str, &'static str, bool)> + Send + Sync + 'static,
    is_bottom: ReadSignal<bool>,
    #[prop(into)] on_selected: Callback<(&'static str, &'static str)>,
) -> impl IntoView {
    view! {
        <div class={format!("flex w-fit flex-col items-center gap-px whitespace-nowrap rounded-lg border border-line bg-surface p-1 shadow-2xl {}", class_name)}
            class=(["-translate-y-full"], move || is_bottom.get())
        >
            {move ||
                items().into_iter()
                  .map(|item| {
                    view! {
                        <button type="button"
                            class="w-full rounded-md px-3 py-2 text-left text-sm font-semibold text-ink
                                transition-colors duration-150 hover:bg-primary hover:text-primary-ink cursor-pointer"
                            class=(["border-b", "border-line"], move || item.2)
                            on:click=move |_| {
                                on_selected.run((item.0, item.1));
                            }>
                            {item.1}
                        </button>
                    }
                }).collect::<Vec<_>>()
            }
        </div>
    }
}
