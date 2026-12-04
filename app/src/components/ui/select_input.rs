use leptos::prelude::*;

pub type SelectOption = (Option<String>, String);

/// The size of the text a select shows; every select is small on a phone, and only the
/// desktop size varies: the project pickers read as labels, so they keep `text-sm`.
#[derive(Default, Clone, Copy)]
pub enum SelectTextSize {
    Base,
    #[default]
    Sm,
}

#[component]
pub fn SelectInput(
    name: String,
    value: ReadSignal<String>,
    set_value: WriteSignal<String>,
    #[prop(optional)] class_name: String,
    #[prop(optional)] text_size: SelectTextSize,
    label: impl Fn() -> String + Send + Sync + 'static,
    #[prop(optional)] title: Option<Box<dyn Fn() -> String + Send + Sync + 'static>>,
    not_selected_text: impl Fn() -> String + Send + Sync + 'static,
    options: impl Fn() -> Vec<SelectOption> + Send + Sync + 'static,
    #[prop(into)] on_change: Callback<String>,
) -> impl IntoView {
    let label_memo = Memo::new(move |_| label());
    let title_memo = Memo::new(move |_| match &title {
        Some(title) => title(),
        None => "".to_owned(),
    });

    let options_memo = Memo::new(move |_| {
        let mut final_options = Vec::new();
        if !not_selected_text().is_empty() {
            final_options.push((Some("".to_owned()), not_selected_text()));
        }
        final_options.extend(options());
        final_options
    });

    let text_classes = match text_size {
        SelectTextSize::Base => "text-xs md:text-base",
        SelectTextSize::Sm => "text-xs md:text-sm",
    };

    view! {
        <select aria-label=label_memo
            id = {name.to_owned()}
            class={format!("select-input border rounded-lg p-2
        focus:outline-4
        h-8 md:h-10 {text_classes}

        transition-[background-color,border-color,box-shadow,color]
        duration-294

        focus:outline-focus-outline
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
        disabled:border-line

        {}

        ", class_name)}
            name = {name}
            title = title_memo
            bind:value=(value, set_value)
            on:change=move |ev| {
                let val = event_target_value(&ev);
                on_change.run(val)
            }
        >
          {move ||  {
                options_memo.get().into_iter()
                .map(|option| view! {
                    <option value={option.0.to_owned()} selected={move || option.0 == Some(value.get())}>{option.1}</option>
                }).collect::<Vec<_>>()
            }}

        </select>
    }
}
