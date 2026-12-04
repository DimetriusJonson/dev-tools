use leptos::prelude::*;
use web_sys::KeyboardEvent;

#[derive(Default)]
pub enum AutocompleteInputStyle {
    #[default]
    Normal,
    Compact,
}

#[component]
pub fn AutocompleteInput(
    #[prop(into, optional)] options: Vec<&'static str>,
    #[prop(optional)] class_name: String,
    #[prop(optional)] input_style: AutocompleteInputStyle,
    placeholder: impl Fn() -> String + Send + Sync + 'static,
    value: ReadSignal<String>,
    set_value: WriteSignal<String>,
    #[prop(into, optional)] on_change: Option<Callback<String>>,
    #[prop(into, optional)] on_press_enter: Option<Callback<()>>,
) -> impl IntoView {
    let (is_open, set_open) = signal(false);
    let (focused_idx, set_focused_idx) = signal::<Option<usize>>(None);
    let placeholder_memo = Memo::new(move |_| placeholder());

    let filtered_options = Memo::new(move |_| {
        let query = value.get().to_lowercase();
        if query.is_empty() {
            Vec::new()
        } else {
            options
                .iter()
                .filter(|opt| opt.to_lowercase().contains(&query))
                .cloned()
                .collect::<Vec<&'static str>>()
        }
    });

    let on_keydown = move |ev: KeyboardEvent| {
        let key = ev.key();
        let list_len = filtered_options.get().len();

        if key == "ArrowDown" {
            ev.prevent_default();
            set_focused_idx.update(|idx| {
                *idx = Some(match *idx {
                    None => 0,
                    Some(i) => (i + 1) % list_len,
                });
            });
        } else if key == "ArrowUp" {
            ev.prevent_default();
            set_focused_idx.update(|idx| {
                *idx = Some(match *idx {
                    None => list_len - 1,
                    Some(i) => {
                        if i == 0 {
                            list_len - 1
                        } else {
                            i - 1
                        }
                    }
                });
            });
        } else if key == "Enter" {
            if let Some(idx) = focused_idx.get() {
                let val = filtered_options.get()[idx].to_string();
                set_value.set(val.to_owned());
                set_open.set(false);
                if let Some(on_change) = on_change {
                    on_change.run(val);
                }
            }

            if let Some(on_press_enter) = on_press_enter {
                on_press_enter.run(());
            }
        } else if key == "Escape" {
            set_open.set(false);
        }
    };

    let input_classes = match input_style {
        AutocompleteInputStyle::Normal => "border rounded-lg p-1 md:p-2 h-8 md:h-10 focus:outline-4 focus:outline-focus-outline".to_owned(),
        AutocompleteInputStyle::Compact => "border-b-2 px-1 md:px-2 h-8 outline-none".to_owned(),
    };

    view! {
        <div class={format!("relative {}", class_name)}>
            <input
                type="text"
                placeholder=placeholder_memo
                title=placeholder_memo
                class={format!("w-full {} text-xs md:text-base
        transition-[background-color,border-color,box-shadow,color]
        duration-294

        bg-surface
        border-line
        text-ink
        hover:ring-line-hover
        hover:border-line-hover
        focus:ring-focus
        focus:border-focus
        active:ring-focus
        active:border-focus

        disabled:text-weak
        disabled:bg-surface-disabled
        disabled:border-line", input_classes)}
                prop:value=value
                on:input=move |ev| {
                    let val = event_target_value(&ev);
                    set_value.set(val.to_owned());
                    set_open.set(true);
                    set_focused_idx.set(None);
                    if let Some(on_change) = on_change {
                        on_change.run(val);
                    };
                }
                on:keydown=on_keydown
                on:blur=move |_| {
                    set_timeout(move || set_open.set(false), std::time::Duration::from_millis(150));
                }
            />

            <Show when=move || is_open.get() && !filtered_options.read().is_empty()>
                {view! {
                        <ul class="fixed z-50 w-fit mt-1 max-h-60 overflow-auto bg-surface border border-line rounded-lg">
                            <ForEnumerate
                                each=move || filtered_options.get()
                                key=|option| option.to_owned()
                                children={move |index:ReadSignal<usize>, option: &'static str| {
                                    let opt_clone = option.to_owned();
                                    view! {
                                        <li
                                            class="px-4 py-2 text-sm text-ink-muted hover:bg-list-hover hover:text-list-hover-ink cursor-pointer transition-colors duration-150"
                                            class=(["bg-blue-500", "text-white"], move || focused_idx.get() == Some(index.get()))
                                            on:click=move |_| {
                                                set_value.set(opt_clone.to_owned());
                                                set_open.set(false);
                                                if let Some(on_change) = on_change {
                                                    on_change.run(opt_clone.to_owned());
                                                };
                                            }
                                        >
                                            {option}
                                        </li>
                                    }
                                }}
                            />
                        </ul>
                }}
            </Show>
        </div>
    }
}
