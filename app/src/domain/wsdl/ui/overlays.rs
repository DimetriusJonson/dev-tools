use leptos::prelude::*;

use crate::components::ui::button::{
    Button, ButtonColor, ButtonHeight, ButtonTextSize, ButtonWidth,
};
use crate::domain::wsdl::context::WsdlContext;
use crate::i18n::*;

/// The buttons that read a WSDL url from the clipboard, with the help text beside them.
#[component]
pub fn WsdlImportBar(
    #[prop(into)] on_import: Callback<()>,
    #[prop(into)] on_cancel_import: Callback<()>,
) -> impl IntoView {
    let i18n = use_i18n();
    let wsdl = use_context::<WsdlContext>().expect("Failed get wsdl context");

    view! {
        <div class="flex flex-col gap-1">
            <div class="flex items-center gap-1">
                <Show when=move || wsdl.importing.get()
                    fallback=move || view! {
                        <Button
                            title=move || t_string!(i18n, wsdl_import).to_owned()
                            label=move || t_string!(i18n, wsdl_import).to_owned()
                            color=ButtonColor::Primary
                            button_width=ButtonWidth::Custom
                            button_height=ButtonHeight::Md
                            text_size=ButtonTextSize::Sm
                            class_name="flex-1 min-w-0 truncate px-2 md:px-4".to_owned()
                            loading=move || false
                            disabled=move || false
                            on_click=move |_| on_import.run(())
                        />

                        <Button
                            title=move || t_string!(i18n, wsdl_import_help).to_owned()
                            label=move || "?".to_owned()
                            color=ButtonColor::Light
                            button_width=ButtonWidth::OneSymbol
                            button_height=ButtonHeight::Md
                            text_size=ButtonTextSize::Sm
                            loading=move || false
                            disabled=move || false
                            on_click=move |_| wsdl.show_help.set(!wsdl.show_help.get_untracked())
                        />
                    }>
                    <Button
                        title=move || t_string!(i18n, wsdl_cancel_import).to_owned()
                        label=move || t_string!(i18n, wsdl_importing).to_owned()
                        color=ButtonColor::Danger
                        button_width=ButtonWidth::Custom
                        button_height=ButtonHeight::Md
                        text_size=ButtonTextSize::Sm
                        class_name="flex-1 min-w-0 overflow-hidden whitespace-nowrap px-2 md:px-4".to_owned()
                        loading=move || false
                        disabled=move || false
                        on_click=move |_| on_cancel_import.run(())
                    />
                </Show>
            </div>

            <Show when=move || wsdl.show_help.get()>
                <p class="text-xs leading-5 opacity-80">
                    {t_string!(i18n, wsdl_import_help_text).to_owned()}
                </p>
            </Show>
        </div>
    }
}

/// The frame of a confirmation dialog: the page dims the rest of the screen itself.
/// `offers_keep` adds the middle answer of a re-import, which fetches again but leaves
/// the bodies the user wrote untouched; a question with nothing to keep leaves it off.
#[component]
pub fn WsdlDialog(
    message: impl Fn() -> String + Send + Sync + 'static,
    #[prop(optional)] offers_keep: bool,
    #[prop(into)] on_confirm: Callback<()>,
    #[prop(into)] on_keep: Callback<()>,
    #[prop(into)] on_cancel: Callback<()>,
) -> impl IntoView {
    let i18n = use_i18n();

    view! {
        <div class="fixed inset-0 z-50 flex items-center justify-center bg-black/50">
            <div class="flex max-w-lg flex-col gap-4 rounded-xl bg-white p-4 shadow-2xl dark:bg-gray-800">
                <p class="text-sm">{move || message()}</p>

                <div class="flex justify-end gap-2">
                    <Button
                        title=move || t_string!(i18n, wsdl_confirm_yes).to_owned()
                        label=move || t_string!(i18n, wsdl_confirm_yes).to_owned()
                        color=ButtonColor::Danger
                        button_width=ButtonWidth::Auto
                        button_height=ButtonHeight::Md
                        text_size=ButtonTextSize::Sm
                        loading=move || false
                        disabled=move || false
                        on_click=move |_| on_confirm.run(())
                    />

                    {if offers_keep {
                        view! {
                            <Button
                                title=move || t_string!(i18n, wsdl_confirm_no).to_owned()
                                label=move || t_string!(i18n, wsdl_confirm_no).to_owned()
                                color=ButtonColor::Light
                                button_width=ButtonWidth::Auto
                                button_height=ButtonHeight::Md
                                text_size=ButtonTextSize::Sm
                                loading=move || false
                                disabled=move || false
                                on_click=move |_| on_keep.run(())
                            />
                        }
                        .into_any()
                    } else {
                        ().into_any()
                    }}

                    <Button
                        title=move || t_string!(i18n, wsdl_confirm_cancel).to_owned()
                        label=move || t_string!(i18n, wsdl_confirm_cancel).to_owned()
                        color=ButtonColor::Light
                        button_width=ButtonWidth::Auto
                        button_height=ButtonHeight::Md
                        text_size=ButtonTextSize::Sm
                        loading=move || false
                        disabled=move || false
                        on_click=move |_| on_cancel.run(())
                    />
                </div>
            </div>
        </div>
    }
}
