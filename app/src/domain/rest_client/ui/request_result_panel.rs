use crate::common::constants::MEDIA_TYPES;
use crate::common::json_processor::format_json;
use crate::common::ui_utils::copy_to_clipboard;
use crate::common::xml_processor::{escape_xml, format_xml};
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::components::layout::tabs::{TabItem, Tabs};
use crate::components::ui::code_editor::{CodeEditor, WrapToggle};
use crate::components::ui::icon_button::{IconButton, IconButtonColor};
use crate::domain::rest_client::model::request_params::RequestParams;
use crate::domain::rest_client::model::request_result::RequestResult;
use crate::domain::rest_client::ui::request_raw_panel::RequestRawPanel;
use crate::domain::rest_client::ui::request_result_attachment::RequestResultAttachment;
use crate::domain::rest_client::ui::request_result_previewer::{RequestResultPreviewer, ShowPreviewHtml};
use crate::i18n::*;
use gloo_net::http::Request;
use json_escape::unescape;
use leptos::html::Div;
use leptos::leptos_dom::logging::console_log;
use leptos::prelude::*;
use leptos::task::spawn_local;
use model::restclient::rest_client_response::{RestClientResponse, RestClientResponseBody};
use web_sys::MouseEvent;

#[component]
pub fn RequestResultPanel(
    params: ReadSignal<RequestParams>,
    response: ReadSignal<Option<RestClientResponse>>,
    node_ref: NodeRef<Div>,
) -> impl IntoView {
    let messages = use_context::<Messages>().expect("Cant get messages context!");
    let i18n = use_i18n();

    let show_preview_html = RwSignal::new(ShowPreviewHtml::None);
    let (proxy_allow, set_proxy_allow) = signal(true);
    let body_wrap = RwSignal::new(false);

    let (tab_selected, set_tab_selected) = signal(0);
    let tab_body_ref = NodeRef::<Div>::new();
    let tab_headers_ref = NodeRef::<Div>::new();
    let tab_request_raw_ref = NodeRef::<Div>::new();

    let (request_result, _) = signal(RequestResult::default());
    let auto_format = RwSignal::new(AutoFormat::Off);

    Effect::new(move || {
        spawn_local(async move {
            set_proxy_allow.set(is_proxy_allow().await);
        });
    });

    Effect::watch(
        move || response.get(),
        move |value, _prev, _| {
            show_preview_html.set(ShowPreviewHtml::None);
            request_result.read_untracked().clear();
            if let Some(response) = value {
                if let Some(error) = &response.error() {
                    show_error(error.to_owned(), messages);
                };

                request_result
                    .read_untracked()
                    .set_status_code()
                    .set(response.status_code().to_string());
                request_result.read_untracked().set_size().set(response.size());
                request_result.read_untracked().set_request_time().set(response.request_time());
                match &response.body() {
                    RestClientResponseBody::Text(body) => {
                        request_result.read_untracked().set_lang().set(
                            response
                                .headers()
                                .iter()
                                .filter(|v| v.0.to_lowercase() == "content-type")
                                .filter_map(|v| get_media_type_code(&v.1))
                                .next()
                                .unwrap_or("html".to_owned()),
                        );

                        request_result.read_untracked().set_body().set(body.to_owned());

                        match auto_format.get_untracked() {
                            AutoFormat::Off => (),
                            AutoFormat::On => {
                                format_response_body(&request_result.read_untracked(), messages, false)
                            }
                            AutoFormat::Inverse => {
                                format_response_body(&request_result.read_untracked(), messages, true)
                            }
                        }
                    }
                    RestClientResponseBody::Attachment(file_name) => {
                        request_result.read_untracked().set_attachment().set((
                            params.read_untracked().url().get_untracked(),
                            file_name.to_owned(),
                        ));
                    }
                    RestClientResponseBody::Image => request_result
                        .read_untracked()
                        .set_image()
                        .set(params.read_untracked().url().get_untracked()),
                    RestClientResponseBody::None => (),
                }

                request_result.read_untracked().set_headers().set(response.headers().clone());
                request_result
                    .read_untracked()
                    .set_request_raw()
                    .set(response.request_raw().to_owned());
            };
        },
        false,
    );

    let on_copy_click = move |_| {
        copy_to_clipboard(&request_result.read_untracked().body().read_untracked());
        show_info(
            t_string!(i18n, rest_client_response_copied_to_clipboard_msg).to_owned(),
            messages,
        );
    };

    let on_format_click = move |e: MouseEvent| {
        let inverse = e.alt_key();
        let active = if inverse { AutoFormat::Inverse } else { AutoFormat::On };
        let next = if auto_format.get_untracked() == active {
            AutoFormat::Off
        } else {
            active
        };
        auto_format.set(next);

        if next != AutoFormat::Off {
            format_response_body(&request_result.read_untracked(), messages, inverse);
        }
    };

    let on_unescape_click = move |e: MouseEvent| {
        let (xml_lang, json_lang) = get_format_lang_by_event(e);

        if request_result.read_untracked().lang().get_untracked() == xml_lang {
            let unescaped_xml =
                match escape_xml(&request_result.read_untracked().body().read_untracked(), false) {
                    Ok(unescaped_value) => unescaped_value,
                    Err(err) => {
                        show_error(err.to_string(), messages);
                        return;
                    }
                };

            request_result.read_untracked().set_body().set(unescaped_xml);
        } else if request_result.read_untracked().lang().get_untracked() == json_lang {
            let unescaped_json =
                match unescape(&request_result.read_untracked().body().get_untracked())
                    .decode_utf8()
                {
                    Ok(unescaped_value) => unescaped_value.to_string(),
                    Err(err) => {
                        show_error(err.to_string(), messages);
                        return;
                    }
                };
            request_result.read_untracked().set_body().set(unescaped_json);
        }
    };

    let preview_on: Signal<bool> = Signal::derive(move || show_preview_html.get() != ShowPreviewHtml::None);

    view! {
        <div node_ref=node_ref class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-lg border border-line bg-surface shadow-panel">

            <Tabs class_name="shrink-0 border-b border-line px-2 py-1.5".to_owned()
                tab_selected set_tab_selected items=move || vec![
                    TabItem::new_simple(t_string!(i18n, rest_client_response_body_tab), tab_body_ref),
                    TabItem::new_simple(t_string!(i18n, rest_client_response_headers_tab), tab_headers_ref),
                    TabItem::new_simple(t_string!(i18n, rest_client_response_request_raw_tab), tab_request_raw_ref)
                ] />

            //Tab Content Panels
            <div class="flex min-h-0 flex-1 flex-col">
                <div node_ref=tab_body_ref class="flex min-h-0 flex-1 flex-col">
                    <div class="flex flex-wrap items-center gap-x-4 gap-y-1 border-b border-line px-3 py-1.5">
                        <span class="text-[12px] font-semibold text-ink-muted">
                            {"Status:"}
                            <span class="ml-1 text-[13px] font-bold text-ink">{move || request_result.read_untracked().status_code().get()}</span>
                        </span>
                        <Show when=move || { request_result.read_untracked().size().read().is_some() }>
                            <span class="text-[12px] font-semibold text-ink-muted">
                                {"Size:"}
                                <span class="ml-1 text-[13px] font-bold text-ink">{move || size::Size::from_bytes(request_result.read_untracked().size().get().unwrap_or_default()).to_string()}</span>
                            </span>
                        </Show>
                        <span class="text-[12px] font-semibold text-ink-muted">
                            {move || format_request_time(request_result.read_untracked().request_time().get())}
                        </span>

                        <label class="flex cursor-pointer select-none items-center gap-1.5 text-[12px] font-semibold text-ink">
                            <input type="checkbox" id="save-response" class="h-4 w-4 accent-primary"
                                bind:value=(params.read_untracked().save_response(), params.read_untracked().set_save_response())
                                prop:checked=params.read_untracked().save_response()
                                />
                            {t_string!(i18n, rest_client_result_save_label).to_owned()}
                        </label>

                        <div class="ml-auto flex items-center gap-1">
                            <WrapToggle wrap=body_wrap />

                            <Show when=move || request_result.read_untracked().lang().read().as_str() == "html">
                                <IconButton
                                    label=move || if proxy_allow.get() { t_string!(i18n, rest_client_response_html_preview_with_proxy).to_owned() } else { t_string!(i18n, rest_client_response_html_preview).to_owned() }
                                    color=Signal::derive(move || if show_preview_html.get() == ShowPreviewHtml::None {
                                        IconButtonColor::Plain
                                    } else {
                                        IconButtonColor::Accent
                                    })
                                    pressed=preview_on
                                    on_click=Callback::new(move |e: MouseEvent| {
                                        if show_preview_html.get_untracked() == ShowPreviewHtml::None {
                                            if e.ctrl_key() {
                                                show_preview_html.set(ShowPreviewHtml::Proxy);
                                            } else {
                                                show_preview_html.set(ShowPreviewHtml::Normal);
                                            }
                                        } else {
                                            show_preview_html.set(ShowPreviewHtml::None);
                                        }
                                    })
                                >
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                        stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                                    >
                                        <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7-10-7-10-7z"></path>
                                        <circle cx="12" cy="12" r="3"></circle>
                                    </svg>
                                </IconButton>
                            </Show>

                            <Show when=move || {
                                let lang = request_result.read_untracked().lang().read();
                                lang.as_str() == "xml" || lang.as_str() == "json"
                            }>
                                <IconButton
                                    label=move || t_string!(i18n, rest_client_result_format_title).to_owned()
                                    color=Signal::derive(move || match auto_format.get() {
                                        AutoFormat::Off => IconButtonColor::Plain,
                                        AutoFormat::On => IconButtonColor::Accent,
                                        AutoFormat::Inverse => IconButtonColor::Danger,
                                    })
                                    pressed=Signal::derive(move || auto_format.get() != AutoFormat::Off)
                                    on_click=Callback::new(on_format_click)
                                >
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                        stroke-linecap="round" aria-hidden="true"
                                    >
                                        <path d="M3 6h18"></path>
                                        <path d="M3 12h12"></path>
                                        <path d="M3 18h15"></path>
                                    </svg>
                                </IconButton>

                                <IconButton
                                    label=move || t_string!(i18n, rest_client_result_unescape_title).to_owned()
                                    color=IconButtonColor::Plain
                                    on_click=Callback::new(on_unescape_click)
                                >
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                        stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                                    >
                                        <path d="m7 21-4.3-4.3c-1-1-1-2.5 0-3.4l9.6-9.6c1-1 2.5-1 3.4 0l5.6 5.6c1 1 1 2.5 0 3.4L13 21"></path>
                                        <path d="M22 21H7"></path>
                                        <path d="m5 11 9 9"></path>
                                    </svg>
                                </IconButton>
                            </Show>

                            <IconButton
                                label=move || t_string!(i18n, copy_to_clipboard_btn_label).to_owned()
                                color=IconButtonColor::Plain
                                on_click=Callback::new(on_copy_click)
                            >
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"
                                    stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"
                                >
                                    <rect x="8" y="8" width="14" height="14" rx="2"></rect>
                                    <path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"></path>
                                </svg>
                            </IconButton>
                        </div>
                    </div>
                    <div class="relative min-h-0 w-full min-w-0 flex-1">
                        <CodeEditor
                            element_id="response-body-code-editor".to_owned()
                            class_name="h-full".to_owned()
                            lang=request_result.read_untracked().lang()
                            value=request_result.read_untracked().body()
                            set_value=request_result.read_untracked().set_body()
                            read_only=true
                            hidden=Box::new(move || request_result.read_untracked().body().read().is_empty() || show_preview_html.get() != ShowPreviewHtml::None)
                            wrap=body_wrap
                        />

                        <RequestResultPreviewer params show_preview_html proxy_allow body={request_result.read_untracked().body()} />

                        <RequestResultAttachment params attachment={request_result.read_untracked().attachment()} />

                        // Image
                        <Show when=move || { !request_result.read_untracked().image().read().is_empty() }>
                            <div class="flex min-h-0 flex-1 items-center justify-center gap-4 p-3">
                                <img class="min-w-0 flex-1 rounded-lg border border-line" src = move || request_result.read_untracked().image().get() alt="Image" />
                            </div>
                        </Show>

                    </div>
                </div>

                <div node_ref=tab_headers_ref class="min-h-0 flex-1 overflow-y-auto p-3 text-[13px] w-full">
                    <div class="overflow-hidden rounded-lg border border-line">
                        <div class="flex flex-col px-3 py-2 whitespace-pre-wrap wrap-break-word break-all" inner_html={move || render_headers(request_result.read_untracked().headers().get())}/>
                    </div>
                </div>

                <RequestRawPanel node_ref=tab_request_raw_ref request_raw=request_result.read_untracked().request_raw() params />
            </div>
        </div>
    }
}

/// State of the response auto-formatting toggle: off, on for the response type, or on with
/// the type inverted (JSON formatted as XML and XML as JSON).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum AutoFormat {
    #[default]
    Off,
    On,
    Inverse,
}

fn format_response_body(result: &RequestResult, messages: Messages, inverse: bool) {
    let target = match (result.lang().get_untracked().as_str(), inverse) {
        ("xml", false) => "xml",
        ("json", false) => "json",
        ("xml", true) => "json",
        ("json", true) => "xml",
        _ => return,
    };

    match target {
        "xml" => match format_xml(&result.body().get_untracked(), 4) {
            Ok(formatted_xml) => result.set_body().set(formatted_xml),
            Err(err) => show_error(format!("Cant format xml: {}", err), messages),
        },
        _ => result.set_body().set(format_json(&result.body().get_untracked(), 4)),
    }
}

fn get_media_type_code(media_type: &str) -> Option<String> {
    MEDIA_TYPES
        .iter()
        .filter(|v| media_type.to_uppercase().contains(&v.0.to_uppercase()))
        .map(|v| v.1.to_owned())
        .next()
}

fn render_headers(headers: Vec<(String, String)>) -> String {
    let list: Vec<String> =
        headers.iter().map(|h| format!("<div class=\"flex flex-row gap-4\"><div class=\"w-1/3\">{}</div><div class=\"w-full\">{}</div></div>", h.0, h.1)).collect();
    list.join("\n")
}

async fn is_proxy_allow() -> bool {
    match Request::get("/rest_client_proxy_allow").build() {
        Ok(request) => match request.send().await {
            Ok(response) => match response.json::<serde_json::Value>().await {
                Ok(value) => value.as_bool().unwrap_or(false),
                Err(err) => {
                    console_log(&format!("Error: {}", err));
                    false
                }
            },
            Err(err) => {
                console_log(&format!("Error: {}", err));
                false
            }
        },
        Err(err) => {
            console_log(&format!("Error: {}", err));
            false
        }
    }
}

fn format_request_time(value: u64) -> String {
    if value > 1000 {
        format!("Time: {:.2} s", value as f64 / 1000.0)
    } else {
        format!("Time: {} ms", value)
    }
}

fn get_format_lang_by_event(e: MouseEvent) -> (&'static str, &'static str) {
    if e.alt_key() { ("json", "xml") } else { ("xml", "json") }
}
