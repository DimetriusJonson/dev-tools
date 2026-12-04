use crate::common::global_vars::{attach_plain_values, describe_var_error};
use crate::components::layout::message_banner::{Messages, show_error, show_warning};
use crate::components::ui::button_world::ButtonWorld;
use crate::domain::rest_client::model::request_info::RequestCommand;
use crate::domain::rest_client::model::request_params::{RequestBodyWireError, RequestParams};
use crate::domain::rest_client::model::rest_client_context::RestClientContext;
use crate::domain::rest_client::util::html_previewer::clear_html_previewer;
use crate::i18n::*;
use gloo_net::http::Request;
use leptos::html::Button;
use leptos::prelude::*;
use leptos::task::spawn_local;
use model::restclient::rest_client_request::RestClientRequest;
use model::restclient::rest_client_response::RestClientResponse;
use web_sys::AbortController;

use crate::common::ui_utils::single_select_option;
use crate::components::ui::select_input::SelectInput;

use crate::components::ui::text_input::TextInput;

#[component]
pub fn RequestParamsUrl(
    params: ReadSignal<RequestParams>,
    set_response: WriteSignal<Option<RestClientResponse>>,
) -> impl IntoView {
    let i18n = use_i18n();
    let messages = use_context::<Messages>().expect("Cant get messages context!");
    let rc_context = use_context::<RestClientContext>().expect("Failed get rc_context");

    let send_btn_node_ref = NodeRef::<Button>::new();

    let (in_progress, set_in_progress) = signal(false);
    let cancel_signal = RwSignal::<Option<AbortController>>::new(None);

    Effect::watch(
        move || rc_context.request.get(),
        move |value, _prev, _| {
            if let Some(cancel_controller) = cancel_signal.get_untracked() {
                cancel_controller.abort();
                return;
            }

            if value.command() == RequestCommand::Run
                && let Some(send_btn) = send_btn_node_ref.get_untracked()
            {
                rc_context.request.write_untracked().set_command(RequestCommand::None);
                send_btn.click();
            }
        },
        false,
    );

    let cancelled_msg_memo =
        Memo::new(move |_| t_string!(i18n, rest_client_request_cancelled).to_owned());

    let on_send_click = move |_| {
        if let Some(cancel_controller) = cancel_signal.get_untracked() {
            cancel_controller.abort();
            return;
        }

        spawn_local(async move {
            set_in_progress.set(true);
            clear_html_previewer();

            let params = params.read_untracked();
            let method = params.method().get_untracked();

            let body = match params.get_body_wire() {
                Ok(body) => body,
                Err(err) => {
                    let message = match err {
                        RequestBodyWireError::FileNotLoaded(name) => {
                            t_display!(i18n, rest_client_multipart_file_missing, name = name)
                                .to_string()
                        }
                        RequestBodyWireError::FormEncode(err) => err.to_string(),
                    };
                    show_error(message, messages);
                    set_in_progress.set(false);
                    return;
                }
            };

            let body_empty = body.body.is_empty();

            let mut headers = Vec::new();

            // A multipart body carries its own boundary, so its content type always wins
            // over a hand-typed one, which would otherwise advertise the wrong boundary.
            if let Some(content_type) = body.content_type.to_owned() {
                headers.push(("Content-Type".to_owned(), content_type));
            } else if !body_empty
                && (&method == "POST" || &method == "PUT")
                && params.content_type().is_none()
            {
                headers.push((
                    "Content-Type".to_owned(),
                    params.body_type().read_untracked().content_type().to_owned(),
                ));
            }

            for header in params.headers().get_untracked().iter() {
                let name = header.name().get_untracked();
                if body.content_type.is_some() && name.to_lowercase() == "content-type" {
                    continue;
                }
                headers.push((name, header.value().get_untracked()));
            }

            let mut rc_request = RestClientRequest::default()
                .with_method(params.method().get_untracked())
                .with_url(params.url().get_untracked())
                .with_headers(headers);

            if body.content_type.is_some() {
                rc_request = rc_request.with_binary_body(&body.body);
            } else {
                rc_request = rc_request.with_body(String::from_utf8(body.body).unwrap_or_default());
            }

            match AbortController::new() {
                Ok(abort_controller) => {
                    cancel_signal.set(Some(abort_controller.clone()));
                    let rc_request = match attach_plain_values(&rc_request).await {
                        Ok(rc_request) => rc_request,
                        Err(error) => {
                            show_error(describe_var_error(i18n, &error), messages);
                            set_in_progress.set(false);
                            cancel_signal.set(None);
                            return;
                        }
                    };
                    match Request::post("/rest_client_send")
                        .abort_signal(Some(&abort_controller.signal()))
                        .json(&rc_request)
                    {
                        Ok(request) => match request.send().await {
                            Ok(response) => {
                                if response.ok() {
                                    match response.json::<RestClientResponse>().await {
                                        Ok(resp) => {
                                            set_response.set(Some(resp));
                                        }
                                        Err(err) => {
                                            show_error(format!("Wrong json: {}", err), messages)
                                        }
                                    }
                                } else {
                                    match response.text().await {
                                        // A variable failure arrives as a code such as
                                        // `unknown-var:token`; the banner explains it
                                        // instead of echoing the code.
                                        Ok(text) => show_error(
                                            describe_var_error(
                                                i18n,
                                                &crate::common::global_vars::VarError::parse(&text),
                                            ),
                                            messages,
                                        ),
                                        Err(err) => show_error(
                                            format!("Cant get response text: {}", err),
                                            messages,
                                        ),
                                    }
                                }
                            }
                            Err(err) => {
                                let error_str = err.to_string();
                                if error_str.contains("AbortError") {
                                    show_warning(cancelled_msg_memo.get_untracked(), messages)
                                } else {
                                    show_error(format!("Failed send request: {}", err), messages)
                                }
                            }
                        },
                        Err(err) => show_error(format!("Failed build request: {}", err), messages),
                    }
                }
                Err(err) => show_error(
                    format!(
                        "Failed build request: {}",
                        err.as_string().unwrap_or_else(|| "Unknown JS error".into())
                    ),
                    messages,
                ),
            }

            set_in_progress.set(false);
            cancel_signal.set(None);
        });
    };

    view! {
        <div class="flex h-14 shrink-0 items-center gap-2 pb-2">
            <SelectInput
                name="method".to_owned()
                label=move || "Method".to_owned()
                class_name="w-[120px] shrink-0".to_owned()
                not_selected_text=move || "".to_owned()
                options=move || {vec![
                    single_select_option("GET"),
                    single_select_option("POST"),
                    single_select_option("PUT"),
                    single_select_option("DELETE"),
                    single_select_option("PATCH"),
                    single_select_option("HEAD"),
                    single_select_option("OPTIONS"),
                    ]}
                on_change=move |_| {}
                value=params.read_untracked().method()
                set_value=params.read_untracked().set_method()
            />

            <TextInput
                name="url".to_owned()
                input_type="text".to_owned()
                class_name="min-w-0 flex-1".to_owned()
                placeholder=move || {t_string!(i18n, rest_client_url_placeholder).to_owned()}
                value=params.read_untracked().url()
                set_value=params.read_untracked().set_url()
                on_press_enter=move |_| {
                    if let Some(send_btn) = send_btn_node_ref.get() {
                        send_btn.click();
                    }
                }
            />

            <ButtonWorld node_ref=send_btn_node_ref
                title=move || t_string!(i18n, rest_client_send_btn_label).to_owned()
                loading=move || in_progress.get()
                on_click=on_send_click
                disabled=move || false
            />

        </div>
    }
}
