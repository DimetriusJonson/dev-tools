use leptos::prelude::*;

pub type SelectOption = (Option<String>, String);

/// Where the select is painted: on a panel, or on the amber bar of the navbar, where the
/// field has to read as one of the bar's pills instead of a form control.
#[derive(Default, Clone, Copy)]
pub enum SelectVariant {
    #[default]
    Field,
    /// A pill on the navbar: the bar's own dark round control, with a light arrow.
    OnNav,
}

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
    #[prop(optional)] variant: SelectVariant,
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
        SelectTextSize::Base => "text-[15px]",
        SelectTextSize::Sm => "text-xs md:text-sm",
    };

    let variant_classes = match variant {
        SelectVariant::Field => "h-8 md:h-10 border border-line-strong bg-surface text-ink \
            hover:border-primary \
            focus:ring-focus focus:border-focus active:ring-focus active:border-focus",
        SelectVariant::OnNav => "select-input-on-nav h-11 rounded-full border-transparent bg-nav-active \
            text-nav-ink pl-5 pr-10 \
            transition-all duration-150 hover:scale-105 active:scale-95 \
            focus-visible:ring-2 focus-visible:ring-nav-ink/70",
    };

    view! {
        <select aria-label=label_memo
            id = {name.to_owned()}
            class={format!("select-input rounded-lg p-2 outline-none focus-visible:ring-2 focus-visible:ring-focus
        {text_classes} font-semibold

        transition-[background-color,border-color,box-shadow,color]
        duration-150

        focus:outline-focus-outline

        disabled:text-weak
        disabled:bg-surface-disabled
        disabled:border-line

        {variant_classes}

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
