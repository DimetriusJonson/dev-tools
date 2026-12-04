use leptos::{ev::MouseEvent, html, prelude::*};

#[derive(Default)]
pub enum ButtonColor {
    #[default]
    Primary,
    Success,
    Light,
    Danger,
    Custom,
}

#[derive(Default, Copy, Clone)]
pub enum ButtonLabel {
    #[default]
    Text,
    RightArrow,
    Share,
}

#[derive(Default)]
pub enum ButtonTextSize {
    Sm,
    #[default]
    Md,
}

#[derive(Default)]
pub enum ButtonWidth {
    #[default]
    Auto,
    OneSymbol,
    Md,
    Lg,
    Custom,
}

#[derive(Default)]
pub enum ButtonHeight {
    Custom,
    #[default]
    Md,
}

#[component]
pub fn Button(
    #[prop(optional)] id: i32,
    label: impl Fn() -> String + Send + Sync + 'static,
    title: impl Fn() -> String + Send + Sync + 'static,
    #[prop(optional)] class_name: String,
    #[prop(optional)] color: ButtonColor,
    #[prop(optional)] label_type: ButtonLabel,
    #[prop(optional)] button_width: ButtonWidth,
    #[prop(optional)] button_height: ButtonHeight,
    #[prop(optional)] text_size: ButtonTextSize,
    loading: impl Fn() -> bool + Send + Sync + 'static,
    disabled: impl Fn() -> bool + Send + Sync + 'static,
    on_click: impl FnMut(MouseEvent) + 'static,
    #[prop(optional)] node_ref: Option<NodeRef<leptos::html::Button>>,
) -> impl IntoView {
    let label_memo = Memo::new(move |_| label());
    let title_memo = Memo::new(move |_| title());
    let loading_memo = Memo::new(move |_| loading());
    let disabled_memo = Memo::new(move |_| disabled());

    let button_element: NodeRef<html::Button> = match node_ref {
        Some(node_ref) => node_ref,
        None => NodeRef::new(),
    };

    let base_classes = "inline-flex select-none rounded-full font-bold justify-center items-center \
        transition-all duration-150 focus-visible:ring-2 focus-visible:ring-focus focus-visible:outline-none"
        .to_owned();

    let variant_classes = match color {
        ButtonColor::Primary => "bg-primary hover:bg-primary-hover text-primary-ink".to_owned(),
        ButtonColor::Success => "bg-emerald-600 hover:bg-emerald-500 text-white".to_owned(),
        ButtonColor::Light => "bg-secondary hover:bg-secondary-hover text-secondary-ink".to_owned(),
        ButtonColor::Danger => "bg-red-800 hover:bg-red-700 text-white".to_owned(),
        ButtonColor::Custom => "".to_owned(),
    };

    let button_width_classes = match button_width {
        ButtonWidth::Auto => "w-auto px-3 md:px-5".to_owned(),
        ButtonWidth::OneSymbol => "w-12 px-2 md:px-4".to_owned(),
        ButtonWidth::Md => "w-32 px-3 md:px-5".to_owned(),
        ButtonWidth::Lg => "w-38 px-3 md:px-5".to_owned(),
        ButtonWidth::Custom => "".to_owned(),
    };

    let button_height_classes = match button_height {
        ButtonHeight::Custom => "".to_owned(),
        ButtonHeight::Md => "h-10 md:h-11 py-1 md:py-2".to_owned(),
    };

    let text_size_classes = match text_size {
        ButtonTextSize::Sm => "text-[13px]".to_owned(),
        ButtonTextSize::Md => "text-[15px]".to_owned(),
    };

    view! {
        <button
            node_ref=button_element
            id={id}
            title=move || title_memo.get()
            aria-label=move || label_memo.get()
            class=move || format!("{} {} {} {} {} {} {} {}", base_classes, variant_classes, button_width_classes, button_height_classes, text_size_classes,
                match loading_memo.get() {
                    true => "inline-flex leading-6 transition ease-in-out duration-150".to_owned(),
                    _ => "".to_owned()
                },
                match loading_memo.get() || disabled_memo.get() {
                    // A button that cannot be used neither lifts on hover nor dims further:
                    // `:hover` still matches a disabled element, so the motion is left out
                    // rather than negated.
                    true => "cursor-not-allowed opacity-60".to_owned(),
                    false => "cursor-pointer hover:scale-105 active:scale-95".to_owned(),
                }, class_name)
            on:click=on_click
            on:mouseup=move |_| if let Some(button) = button_element.get() { button.blur().expect("Failed button blur"); }
            disabled=disabled_memo
           >

           <Show
                when=move || loading_memo.get()
                fallback=move || view! { <ButtonLabel label_memo label_type /> }
            >
                <svg class="animate-spin [animation-duration:500ms] h-5 w-5" xmlns="http://w3.org" fill="none" viewBox="0 0 24 24">
                    <circle class="opacity-25" cx="12" cy="12" r="10" stroke="currentColor" stroke-width="4"></circle>
                    <path class="opacity-75" fill="currentColor" d="M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z"></path>
                </svg>
                "\u{00A0}"
            </Show>

        </button>
    }
}

#[component]
fn ButtonLabel(label_memo: Memo<String>, label_type: ButtonLabel) -> impl IntoView {
    match label_type {
        ButtonLabel::Text => view! {{label_memo}}.into_any(),
        ButtonLabel::RightArrow => view! {
            <svg class="w-full h-4"
                xmlns="http://w3.org"
                viewBox="0 0 40 24"
                fill="none"
                stroke="currentColor"
                stroke-width="3"
                stroke-linecap="round"
                stroke-linejoin="round"
            >
                <path d="M0 12h40"></path>
                <path d="m38 5 7 7-7 7"></path>
            </svg>
        }
        .into_any(),
        ButtonLabel::Share => view! {
            <svg class="w-full h-4"
                xmlns="http://w3.org"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                stroke-linecap="round"
                stroke-linejoin="round"
            >
                <circle cx="18" cy="5" r="3"></circle>
                <circle cx="6" cy="12" r="3"></circle>
                <circle cx="18" cy="19" r="3"></circle>
                <line x1="8.59" y1="13.51" x2="15.42" y2="17.49"></line>
                <line x1="15.41" y1="6.51" x2="8.59" y2="10.49"></line>
            </svg>
        }
        .into_any(),
    }
}
