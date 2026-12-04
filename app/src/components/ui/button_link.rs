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

    let base_classes = "rounded-3xl cursor-pointer font-medium px-4 py-1 md:py-2 h-8dvh md:h-10 justify-center items-center text-center text-sm md:text-base 
        transition-[background-color,border-color,box-shadow,color] duration-294".to_owned();

    let variant_classes = move || match color() {
        ButtonLinkColor::Ghost => "text-link dark:text-link-dark".to_owned(),
        ButtonLinkColor::Light => "bg-gray-200 dark:hover:bg-gray-50 hover:bg-gray-300 text-black".to_owned(),
        ButtonLinkColor::Black => "bg-black hover:bg-gray-900 text-white".to_owned(),
        ButtonLinkColor::Brown => "bg-yellow-900/80 hover:bg-yellow-700 text-gray-50".to_owned(),
        ButtonLinkColor::Primary => "bg-primary hover:bg-primary/80 text-black".to_owned(),
    };

    let text_size_classes = match text_size {
        ButtonLinkTextSize::Sm => "text-sm".to_owned(),
        ButtonLinkTextSize::Md => "text-base".to_owned(),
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
                format!(
                    "rounded-3xl cursor-pointer flex items-center justify-center w-10 md:w-12 h-8dvh md:h-10 transition-[background-color,color] duration-294 {}",
                    match color.get() {
                        ButtonIconLinkColor::Active => "bg-black hover:bg-gray-900 text-white",
                        ButtonIconLinkColor::Idle => "bg-yellow-900/80 hover:bg-yellow-700 text-gray-50",
                    },
                )
            }
        >
            {children()}
        </a>
    }
}
