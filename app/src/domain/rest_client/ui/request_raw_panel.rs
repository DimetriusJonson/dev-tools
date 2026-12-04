use leptos::html::Div;
use leptos::prelude::*;
use web_sys::MouseEvent;

use crate::common::ui_utils::copy_to_clipboard;
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::components::ui::button::{Button, ButtonHeight, ButtonWidth};
use crate::domain::rest_client::model::request_info::RequestCommand;
use crate::domain::rest_client::model::request_params::RequestParams;
use crate::domain::rest_client::model::rest_client_context::RestClientContext;
use crate::domain::rest_client::util::curl_builder::{
    build_curl_bash_cmd, build_curl_win_cmd, request_from_params,
};
use crate::i18n::*;

#[component]
pub fn RequestRawPanel(
    request_raw: ReadSignal<String>,
    node_ref: NodeRef<Div>,
    params: ReadSignal<RequestParams>,
) -> impl IntoView {
    let messages = use_context::<Messages>().expect("Cant get messages context!");
    let i18n = use_i18n();
    let rc_context = use_context::<RestClientContext>().expect("Failed get rc_context");

    // A template is expanded on send, so a command exported from the page would carry
    // the raw placeholder instead; and a secure value must never reach the clipboard.
    let has_templates = move || {
        let request = request_from_params(&params.read_untracked());
        model::global_vars::has_template(&request.url)
            || request.headers.iter().any(|header| {
                model::global_vars::has_template(&header.name)
                    || model::global_vars::has_template(&header.value)
            })
            || model::global_vars::has_template(&request.body)
            || request.multipart.as_ref().is_some_and(|(fields, _)| {
                fields.iter().any(|field| model::global_vars::has_template(&field.value))
            })
    };

    let reject_templates = move || {
        if has_templates() {
            show_error(t_string!(i18n, vars_curl_unavailable).to_owned(), messages);
            return true;
        }
        false
    };

    let on_build_c_url = move |_| {
        if reject_templates() {
            return;
        }
        let cmd = build_curl_bash_cmd(&params.read_untracked());

        copy_to_clipboard(&cmd);
        show_info(t_string!(i18n, rest_client_curl_copied).to_owned(), messages);
    };

    let on_build_c_url_win = move |_| {
        if reject_templates() {
            return;
        }
        let cmd = build_curl_win_cmd(&params.read_untracked());

        copy_to_clipboard(&cmd);
        show_info(t_string!(i18n, rest_client_curl_copied).to_owned(), messages);
    };

    Effect::watch(
        move || rc_context.request.get(),
        move |value, _prev, _| {
            match value.command() {
                RequestCommand::CopyCUrl => {
                    if let Ok(mouse_event) = MouseEvent::new("click") {
                        on_build_c_url(mouse_event)
                    }
                }
                RequestCommand::CopyCUrlWin => {
                    if let Ok(mouse_event) = MouseEvent::new("click") {
                        on_build_c_url_win(mouse_event)
                    }
                }
                _ => (),
            }
            rc_context.request.write_untracked().set_command(RequestCommand::None);
        },
        false,
    );

    view! {
        <div class="flex min-h-0 flex-1 flex-col gap-3 p-3 w-full" node_ref=node_ref>
            <div class="flex flex-wrap gap-2">
                <Button
                    title=move || t_string!(i18n, rest_client_curl_build_btn_title).to_owned()
                    label=move || "cURL (Posix)".to_owned()
                    class_name="h-8".to_owned()
                    button_width=ButtonWidth::Auto
                    button_height=ButtonHeight::Custom
                    loading=move || false
                    on_click=on_build_c_url
                    disabled=move || has_templates()
                />
                <Button
                    title=move || t_string!(i18n, rest_client_curl_build_btn_title).to_owned()
                    label=move || "cURL (Windows)".to_owned()
                    class_name="h-8".to_owned()
                    button_width=ButtonWidth::Auto
                    button_height=ButtonHeight::Custom
                    loading=move || false
                    on_click=on_build_c_url_win
                    disabled=move || has_templates()
                />
            </div>
            <p class="text-[12px] text-ink-muted">{move || t_string!(i18n, vars_raw_hint).to_string()}</p>
            <pre class="min-h-0 flex-1 overflow-auto w-full rounded-lg border border-line bg-surface-alt p-3 text-[12px] leading-snug whitespace-pre-wrap break-all">{request_raw}</pre>
        </div>
    }
}
