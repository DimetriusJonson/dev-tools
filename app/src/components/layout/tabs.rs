use leptos::{html::Div, leptos_dom::logging::console_log, prelude::*};

#[derive(Clone, Debug)]
pub struct TabItem {
    name: String,
    title: String,
    node_ref: NodeRef<Div>,
}

#[component]
pub fn Tabs(
    #[prop(optional)] class_name: String,
    items: impl Fn() -> Vec<TabItem> + Send + Sync + 'static,
    tab_selected: ReadSignal<usize>,
    set_tab_selected: WriteSignal<usize>,
) -> impl IntoView {
    move || {
        Effect::new({
            let tabs = items();
            move |_| {
                if let Err(err) = update_selected(&tabs, tab_selected.get()) {
                    console_log(&err.to_string());
                }
            }
        });

        Effect::watch(
            move || tab_selected.get(),
            {
                let tabs = items();
                move |value, prev, _| {
                    if (prev.is_none_or(|prev| value != prev))
                        && let Err(err) = update_selected(&tabs.clone(), *value)
                    {
                        console_log(&err.to_string());
                    }
                }
            },
            false,
        );

        let tabs = items();
        let tabs2 = items();
        view! {
             <nav class={format!("flex items-center gap-1 {}", class_name)} aria-label="Tabs" role="tablist" aria-orientation="horizontal">

                 <ForEnumerate
                     each=move || tabs.clone()
                     key=|tab| tab.name.to_owned()
                     let(idx, tab)
                 >
                     <button role="tab"
                         title=tab.title
                         class="inline-flex items-center justify-center gap-1 rounded-md px-3 py-1.5 text-sm font-bold transition-colors duration-150 disabled:opacity-50 disabled:pointer-events-none focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-focus cursor-pointer"
                         aria-selected=move || tab_selected.get() == idx.get()
                         // One class name per entry: the class list adds each entry as a single
                         // token, so a string with spaces is rejected by the DOM and never applies.
                         class=(["text-ink-muted", "hover:text-ink", "hover:bg-surface-hover"], move || tab_selected.get() != idx.get())
                         class=(["bg-surface-alt", "text-ink", "hover:bg-surface-alt-hover"], move || tab_selected.get() == idx.get())
                         on:click={let tabs = tabs2.clone();
                            move |_event| {
                                set_tab_selected.set(idx.get());
                                if let Err(err) = update_selected(&tabs, idx.get()) {
                                    console_log(&err.to_string());
                                }
                            }
                        }
                     >
                     {tab.name}
                     </button>
                 </ ForEnumerate>

             </nav>
        }
    }
}

fn update_selected(tabs: &[TabItem], tab_selected: usize) -> Result<(), String> {
    for tab in tabs.iter() {
        if let Some(tab_elem) = tab.node_ref.get_untracked() {
            tab_elem
                .class_list()
                .add_1("hidden")
                .map_err(|err| err.as_string().unwrap_or_else(|| "Unknown JS error".into()))?;
            tab_elem
                .class_list()
                .remove_1("block")
                .map_err(|err| err.as_string().unwrap_or_else(|| "Unknown JS error".into()))?;
        }
    }

    if let Some(tab_node) = tabs
        .iter()
        .enumerate()
        .filter(|(idx, _tab)| *idx == tab_selected)
        .map(|(_idx, tab)| tab.node_ref)
        .next()
        && let Some(tab_elem) = tab_node.get_untracked()
    {
        tab_elem
            .class_list()
            .add_1("block")
            .map_err(|err| err.as_string().unwrap_or_else(|| "Unknown JS error".into()))?;
        tab_elem
            .class_list()
            .remove_1("hidden")
            .map_err(|err| err.as_string().unwrap_or_else(|| "Unknown JS error".into()))?;
    }

    Ok(())
}

impl TabItem {
    pub fn new(name: &str, title: &str, node_ref: NodeRef<Div>) -> Self {
        Self { name: name.to_owned(), title: title.to_owned(), node_ref }
    }

    pub fn new_simple(name: &str, node_ref: NodeRef<Div>) -> Self {
        Self { name: name.to_owned(), title: "".to_owned(), node_ref }
    }
}
