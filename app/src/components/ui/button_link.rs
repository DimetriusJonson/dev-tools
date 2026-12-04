use leptos::prelude::*;

#[derive(Default)]
pub enum ButtonLinkColor {
    Ghost,
    #[default] 
    Light,
     Black, 
     Brown,
     Primary
}

#[derive(Default)]
pub enum ButtonLinkTextSize {
    Sm,
    #[default] 
    Md,
}

#[derive(Default)]
pub enum ButtonLinkWidth {
    Auto,
    #[default] 
    Md,
    Lg,
}

#[component]
pub fn ButtonLink(
    #[prop(optional)] id: i32,
    label: impl Fn() -> String + Send + Sync + 'static,
    #[prop(optional)] title: Option<Box<dyn Fn() -> String + Send + Sync + 'static>>,
    href: String,
    color: impl Fn() -> ButtonLinkColor + Send + Sync + 'static,

    #[prop(optional)] text_size: ButtonLinkTextSize,
    #[prop(optional)] button_width: ButtonLinkWidth,
    #[prop(optional)] class_name: String,
) -> impl IntoView {
    let label_memo = Memo::new(move |_| label());
    let title_memo = Memo::new(move |_| match &title {
        Some(title) => title(),
        None => "".to_owned(),
    });

    let base_classes = "inline-flex shrink-0 rounded-full cursor-pointer font-semibold px-6 py-2.5 h-11 justify-center items-center text-center 
        transition-all duration-150 hover:scale-105 active:scale-95".to_owned();

    let variant_classes = move || match color() {
        ButtonLinkColor::Ghost => "text-link".to_owned(),
        ButtonLinkColor::Light => "bg-secondary text-secondary-ink".to_owned(),
        ButtonLinkColor::Black => "bg-nav-active text-nav-ink shadow-pill".to_owned(),
        ButtonLinkColor::Brown => "bg-nav-inactive text-nav-ink".to_owned(),
        ButtonLinkColor::Primary => "bg-primary hover:bg-primary-hover text-primary-ink".to_owned(),
    };

    let text_size_classes = match text_size {
        ButtonLinkTextSize::Sm => "text-[13px]".to_owned(),
        ButtonLinkTextSize::Md => "text-[15px]".to_owned(),
    };

    let button_width_classes = match button_width {
        ButtonLinkWidth::Auto => "w-auto".to_owned(),
        ButtonLinkWidth::Md => "w-32".to_owned(),
        ButtonLinkWidth::Lg => "w-38".to_owned(),
    };

    view! {
        <a id=id aria-label=label_memo href=href title=title_memo
            class=move || format!("{} {} {} {} {}", base_classes, variant_classes(), text_size_classes, button_width_classes, class_name)>
            {label_memo}
        </a>
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum ButtonIconLinkColor {
    /// The page the link leads to is open.
    Active,
    #[default]
    Idle,
}

/// An icon-only nav link. It shares the round shape and the height of the theme switch
/// beside it, and the label it takes is only read by a screen reader and the tooltip,
/// because the visible content is the icon.
#[component]
pub fn ButtonIconLink(
    label: impl Fn() -> String + Send + Sync + 'static,
    href: String,
    #[prop(into)] color: Signal<ButtonIconLinkColor>,
    children: Children,
) -> impl IntoView {
    let label_memo = Memo::new(move |_| label());

    view! {
        <a
            aria-label=label_memo
            href=href
            title=label_memo
            aria-current=move || match color.get() {
                ButtonIconLinkColor::Active => Some("page"),
                ButtonIconLinkColor::Idle => None,
            }
            class=move || {
                let active_ring = match color.get() {
                    ButtonIconLinkColor::Active => "ring-2 ring-primary",
                    ButtonIconLinkColor::Idle => "",
                };
                format!(
                    "rounded-full cursor-pointer flex items-center justify-center w-11 h-11 bg-nav-active text-nav-ink transition-all duration-150 hover:scale-105 active:scale-95 {active_ring}"
                )
            }
        >
            {children()}
        </a>
    }
}
