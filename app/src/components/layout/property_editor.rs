use crate::{
    components::ui::{
        autocomplete_input::AutocompleteInputStyle,
        icon_button::{IconButton, IconButtonColor, IconButtonSize},
    },
    i18n::use_i18n,
};
use leptos::prelude::*;
use leptos_i18n::t_string;
use web_sys::MouseEvent;

use crate::components::ui::autocomplete_input::AutocompleteInput;

pub trait KeyValueTableItem {
    fn id(&self) -> String;
    fn name(&self) -> ReadSignal<String>;
    fn set_name(&self) -> WriteSignal<String>;
    fn value(&self) -> ReadSignal<String>;
    fn set_value(&self) -> WriteSignal<String>;
}

#[component]
pub fn PropertyEditor<E>(
    key_label: impl Fn() -> String + Send + Sync + 'static,
    value_label: impl Fn() -> String + Send + Sync + 'static,
    items: impl Fn() -> Vec<E> + Send + Sync + 'static,
    #[prop(into, optional)] key_options: Vec<&'static str>,
    #[prop(into, optional)] value_options: Vec<&'static str>,
    #[prop(into)] on_add: Callback<(String, String)>,
    #[prop(into)] on_delete: Callback<String>,
    #[prop(into)] on_change_key: Callback<(String, String)>,
    #[prop(into)] on_change_value: Callback<(String, String)>,
) -> impl IntoView
where
    E: KeyValueTableItem + Send + Sync + Clone + 'static,
{
    let i18n = use_i18n();

    let key_label_memo = Memo::new(move |_| key_label());
    let value_label_memo = Memo::new(move |_| value_label());

    // One grid for the header row and for every item row, so the rule between the two
    // columns and the room the trailing button takes always fall in the same place.
    let grid_classes = "grid grid-cols-[minmax(0,1fr)_minmax(0,2fr)_2.5rem] items-center";
    let key_cell_classes = "min-w-0 border-r border-line";
    let value_cell_classes = "min-w-0";

    let (key, set_key) = signal("".to_owned());
    let (value, set_value) = signal("".to_owned());

    let on_add_click = move |_: MouseEvent| {
        on_add.run((key.get_untracked(), value.get_untracked()));
        set_key.set("".to_owned());
        set_value.set("".to_owned());
    };

    view! {
        <div class="flex flex-col overflow-hidden rounded-lg border border-line bg-surface">
            <div class=format!("{grid_classes} border-b border-line bg-surface-alt")>
                <AutocompleteInput
                    class_name=key_cell_classes.to_owned()
                    placeholder=move || key_label_memo.get()
                    input_style=AutocompleteInputStyle::Compact
                    options={key_options.clone()}
                    on_change=move |_| {}
                    value=key
                    set_value=set_key
                />
                <AutocompleteInput
                    class_name=value_cell_classes.to_owned()
                    placeholder=move || value_label_memo.get()
                    input_style=AutocompleteInputStyle::Compact
                    options={value_options.clone()}
                    on_press_enter=move |_| {
                        if let Ok(mouse_event) = MouseEvent::new("click") {
                            on_add_click(mouse_event)
                        }
                    }
                    value=value
                    set_value=set_value
                />
                <div class="flex items-center justify-center">
                    <IconButton
                        label=move || {t_string!(i18n, add_btn).to_owned()}
                        color=IconButtonColor::Accent
                        size=IconButtonSize::Sm
                        on_click=Callback::new(on_add_click)
                    >
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4"
                            stroke-linecap="round" aria-hidden="true"
                        >
                            <path d="M12 5v14"></path>
                            <path d="M5 12h14"></path>
                        </svg>
                    </IconButton>
                </div>
            </div>

            <For
                each=move || items()
                key=|key| key.id()
                children=move |item| {
                    view! {
                        <div class=format!("{grid_classes} group relative border-b border-line")>
                            <AutocompleteInput
                                class_name=format!("{key_cell_classes} font-semibold")
                                placeholder=move || key_label_memo.get()
                                input_style=AutocompleteInputStyle::Compact
                                options={key_options.clone()}
                                on_change={
                                    let id = item.id();
                                    move |value: String| {
                                      on_change_key.run((id.to_owned(), value.to_owned()));
                                    }
                                }
                                value=item.name()
                                set_value=item.set_name()
                            />
                            <AutocompleteInput
                                class_name=value_cell_classes.to_owned()
                                placeholder=move || value_label_memo.get()
                                input_style=AutocompleteInputStyle::Compact
                                options={value_options.clone()}
                                on_change={
                                    let id = item.id();
                                    move |value: String| {
                                        on_change_value.run((id.to_owned(), value));
                                    }
                                }
                                value=item.value()
                                set_value=item.set_value()
                            />
                            <div class="flex items-center justify-center">
                                <button
                                    type="button"
                                    title=move || t_string!(i18n, delete_btn).to_owned()
                                    aria-label=move || t_string!(i18n, delete_btn).to_owned()
                                    class="flex h-7 w-7 items-center justify-center \
                                        rounded-md text-ink-faint opacity-0 transition-all duration-150 hover:scale-110 \
                                        hover:text-danger focus-visible:opacity-100 group-hover:opacity-100"
                                    on:click={
                                        let id = item.id();
                                        move |_| {
                                            on_delete.run(id.to_owned());
                                        }
                                    }
                                >
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                        stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                                        class="h-[15px] w-[15px]"
                                    >
                                        <path d="M3 6h18"></path>
                                        <path d="M19 21v-2a2 2 0 0 0-2-2H7a2 2 0 0 0-2-2v2"></path>
                                        <path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"></path>
                                    </svg>
                                </button>
                            </div>
                        </div>
                    }
                }
            />
        </div>
    }
}
