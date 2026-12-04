use std::time::Duration;

use cookie::Cookie;
use leptos::prelude::*;
use leptos_router::{components::RoutingProgress, hooks::use_location};
use model::{
    constants::{RC_REQ_DATA_PARAM_NAME, RC_SRC_URL_PARAM_NAME},
    restclient::rest_client_request::RestClientRequest,
};
use url::Url;
use web_sys::HtmlIFrameElement;

use crate::{
    common::ui_utils::{create_cookie, get_browser_host_info},
    components::layout::message_banner::{Messages, show_error},
    domain::rest_client::{
        model::{
            request_params::{RequestBodyWireError, RequestParams},
            rest_client_context::RestClientContext,
        },
        util::html_previewer::{add_head_base_tag, clear_html_previewer, init_html_previewer},
    },
    i18n::*,
};

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ShowPreviewHtml {
    None,
    Proxy,
    Normal,
}

#[component]
pub fn RequestResultPreviewer(
    params: ReadSignal<RequestParams>,
    show_preview_html: RwSignal<ShowPreviewHtml>,
    proxy_allow: ReadSignal<bool>,
    body: ReadSignal<String>,
) -> impl IntoView {
    let messages = use_context::<Messages>().expect("Cant get messages context!");
    let rc_context = use_context::<RestClientContext>().expect("Failed get rc_context");
    let i18n = use_i18n();
    let location = use_location();

    let (preview_sandbox, set_preview_sandbox) = signal("");
    let (preview_loading, set_preview_loading) = signal(false);

    Effect::watch(
        move || location.pathname.get(),
        move |_value, _prev, _| {
            clear_html_previewer();
        },
        false,
    );

    Effect::new(move || {
        clear_html_previewer();
    });

    Effect::watch(
        move || show_preview_html.get(),
        move |value, _prev, _| match *value {
            ShowPreviewHtml::Proxy => {
                set_preview_sandbox.set("allow-scripts allow-popups allow-same-origin");
                if let Err(err) = init_html_previewer(
                    proxy_allow.get_untracked(),
                    rc_context.request.read_untracked().url(),
                ) {
                    show_error(err, messages)
                }
            }
            ShowPreviewHtml::Normal => {
                set_preview_sandbox.set("");
                if let Err(err) =
                    init_html_previewer(false, rc_context.request.read_untracked().url())
                {
                    show_error(err, messages)
                }
            }
            ShowPreviewHtml::None => {
                clear_html_previewer();
            }
        },
        false,
    );

    Effect::watch(
        move || rc_context.request.get(),
        move |_value, _prev, _| {
            show_preview_html.set(ShowPreviewHtml::None);
        },
        false,
    );

    let get_preview_src_doc = move || {
        set_preview_loading.set(true);
        let mut html = body.get();
        if proxy_allow.get_untracked()
            && show_preview_html.get_untracked() == ShowPreviewHtml::Proxy
        {
            None
        } else {
            add_head_base_tag(&mut html, rc_context.request.read_untracked().url());
            Some(html)
        }
    };

    let get_preview_src = move || {
        set_preview_loading.set(true);
        if proxy_allow.get_untracked()
            && show_preview_html.get_untracked() == ShowPreviewHtml::Proxy
        {
            // The preview is a request of its own, so a template in it would reach the
            // target literally: the proxy only expands what `/rest_client_send` sends.
            let target_url = rc_context.request.get_untracked().url().to_owned();
            let request = match build_preview_request(
                &params.read_untracked(),
                rc_context.request.get_untracked().method().to_owned(),
                target_url.clone(),
            ) {
                Ok(request) => request,
                Err(err) => {
                    let message = match err {
                        RequestBodyWireError::FileNotLoaded(name) => {
                            t_display!(i18n, rest_client_multipart_file_missing, name = name)
                                .to_string()
                        }
                        RequestBodyWireError::FormEncode(err) => err.to_string(),
                    };
                    show_error(message, messages);
                    set_preview_loading.set(false);
                    return None;
                }
            };
            if model::global_vars::request_has_template(&request) {
                show_error(t_string!(i18n, vars_preview_unavailable).to_owned(), messages);
                set_preview_loading.set(false);
                return None;
            }

            if let Ok(mut url) = Url::parse(rc_context.request.get_untracked().url())
                && let Ok(host_info) = get_browser_host_info()
            {
                url.set_scheme(&host_info.0)
                    .unwrap_or_else(|_| panic!("Cant set url scheme {}", host_info.0));
                url.set_host(Some(&host_info.1))
                    .unwrap_or_else(|_| panic!("Cant set url host {} ", host_info.1));
                url.set_port(host_info.2)
                    .unwrap_or_else(|_| panic!("Cant set url port {:?}", host_info.2));
                url.query_pairs_mut()
                    .append_pair(RC_SRC_URL_PARAM_NAME, rc_context.request.get_untracked().url());

                if let Ok(json) = serde_json::to_string(&request).map_err(|err| err.to_string()) {
                    url.query_pairs_mut().append_pair(RC_REQ_DATA_PARAM_NAME, &json);
                }

                // Create cookies from current request
                let cookies: Vec<String> = params
                    .read_untracked()
                    .headers()
                    .read_untracked()
                    .iter()
                    .filter(|h| h.name().read_untracked().to_lowercase() == "cookie")
                    .map(|h| h.value().get_untracked())
                    .collect();

                for cookie in cookies
                    .iter()
                    .flat_map(|value| value.split(';'))
                    .filter_map(|cookie| Cookie::parse_encoded(cookie.to_owned()).ok())
                {
                    if let Err(err) = create_cookie(cookie.name(), cookie.value(), None) {
                        show_error(err, messages);
                    }
                }

                Some(url.to_string())
            } else {
                None
            }
        } else {
            None
        }
    };

    view! {
        <Show when=move || { show_preview_html.get() != ShowPreviewHtml::None }>
            <div class="flex h-full min-h-0 w-full flex-col">
                <div class="progress-container pt-0 mt-0">
                    <RoutingProgress is_routing=preview_loading max_time=Duration::from_millis(250) />
                </div>
                <iframe class="min-h-0 w-full flex-1 rounded-lg border border-line bg-surface"
                    src=get_preview_src
                    srcdoc=get_preview_src_doc
                    sandbox=preview_sandbox
                    on:load=move |event| {
                        let elem = event_target::<HtmlIFrameElement>(&event);
                        if let Some(cw) = elem.content_window() &&
                            let Ok(href) = cw.location().href() &&
                            let Ok(base_url) = url::Url::parse(rc_context.request.read_untracked().url()) &&
                            let Ok(mut href_url) = url::Url::parse(&href) &&
                            href_url.set_scheme(base_url.scheme()).is_ok() &&
                            href_url.set_host(base_url.host_str()).is_ok()
                            && let Err(err) = init_html_previewer(true, href_url.as_ref()) {
                                show_error(err, messages);
                            }
                        set_preview_loading.set(false);
                    }
                    on:error=move |_| {
                        set_preview_loading.set(false);
                    }
                >
                </iframe>
            </div>
        </Show>

    }
}

/// The request the proxy preview sends, assembled the same way the send path does: the
/// preview is a fetch of its own, so it has to carry the method, the headers and the
/// body separately rather than reuse the stored request.
fn build_preview_request(
    params: &RequestParams,
    method: String,
    url: String,
) -> Result<RestClientRequest, RequestBodyWireError> {
    let body = params.get_body_wire()?;
    let mut headers: Vec<(String, String)> = params
        .headers()
        .read_untracked()
        .iter()
        .map(|header| (header.name().get_untracked(), header.value().get_untracked()))
        .collect();

    // A multipart body carries the boundary its bytes were built with, so a hand-typed
    // Content-Type must not replace it.
    if let Some(content_type) = body.content_type {
        headers.retain(|header| header.0.to_lowercase() != "content-type");
        headers.push(("Content-Type".to_owned(), content_type));
        return Ok(RestClientRequest::default()
            .with_method(method)
            .with_url(url)
            .with_headers(headers)
            .with_binary_body(&body.body));
    }

    Ok(RestClientRequest::default()
        .with_method(method)
        .with_url(url)
        .with_headers(headers)
        .with_body(String::from_utf8(body.body).unwrap_or_default()))
}
