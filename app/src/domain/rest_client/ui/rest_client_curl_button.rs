use http::Method;
use leptos::{prelude::*, task::spawn_local};

use crate::common::curl_parser::{
    parsed_request::{CurlBodyType, ParsedRequest},
    parser::parse_curl_cmd,
};
use crate::domain::rest_client::model::request_body_kind::RequestBodyKind;
use crate::domain::rest_client::model::request_body_multipart::stored_file_rows_json;
use crate::domain::rest_client::model::rest_client_context::RestClientContext;
use crate::domain::rest_client::util::request_store::{
    RequestFieldKind, generate_request_id, set_stored_requests_ids, set_stored_value,
};
use crate::i18n::*;
use crate::{
    common::ui_utils::paste_from_clipboard,
    components::layout::message_banner::{Messages, show_error},
    domain::rest_client::model::request_info::RequestInfo,
};

#[component]
pub fn RestClientCUrlButton(
    requests: ReadSignal<Vec<RwSignal<RequestInfo>>>,
    set_requests: WriteSignal<Vec<RwSignal<RequestInfo>>>,
) -> impl IntoView {
    let messages = use_context::<Messages>().expect("Cant get messages context!");
    let i18n = use_i18n();
    let rc_context = use_context::<RestClientContext>().expect("Failed get rc_context");

    let on_import_c_url = move |_| {
        let rc_context = rc_context.clone();
        spawn_local(async move {
            let Some(curl_cmd) = paste_from_clipboard().await else {
                return;
            };
            let Some(parsed_request) = parse_curl_cmd(&curl_cmd) else {
                show_error(t_string!(i18n, rest_client_import_invalid).to_owned(), messages);
                return;
            };

            import_parsed_request(&parsed_request, &rc_context, &requests, &set_requests);
        })
    };

    view! {

        <button type="button"
            class="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg border border-line bg-surface \
                transition-all duration-150 hover:scale-105 hover:bg-curl-hover active:scale-95 \
                focus-visible:ring-2 focus-visible:ring-focus focus-visible:outline-none"
            title=move || t_string!(i18n, rest_client_curl_import_title)
            aria-label=move || t_string!(i18n, rest_client_curl_import_title)
            on:click=on_import_c_url
        >
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1021 854" class="h-[17px] w-[17px] stroke-curl">
                <g fill="none" stroke-width="34" transform="translate(17 17)">
                    <circle cx="58" cy="529" r="58"/>
                    <circle cx="58" cy="263" r="58"/>
                    <path stroke-width="100" d="M596 101 234 721"/>
                    <circle cx="210" cy="762" r="58"/>
                    <circle cx="621" cy="58" r="58"/>
                    <path stroke-width="100" d="M904 101 542 721"/>
                    <circle cx="929" cy="58" r="58"/>
                    <circle cx="518" cy="762" r="58"/>
                </g>
            </svg>
        </button>


    }
}

/// The parser keeps the URL exactly as the command spells it; the old panel expects a
/// scheme, so a scheme-less host gets `http://` like the rest of the page does.
fn normalized_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.contains("://") { trimmed.to_owned() } else { format!("http://{}", trimmed) }
}

fn import_parsed_request(
    parsed_request: &ParsedRequest,
    rc_context: &RestClientContext,
    requests: &ReadSignal<Vec<RwSignal<RequestInfo>>>,
    set_requests: &WriteSignal<Vec<RwSignal<RequestInfo>>>,
) {
    let url = normalized_url(&parsed_request.url);
    let request = RequestInfo::new(
        generate_request_id(rc_context.project.read_only()),
        rc_context.project_id(),
        url.clone(),
        "".to_owned(),
        parsed_request.method.parse::<Method>().unwrap_or(Method::GET).to_string(),
    );

    // Everything the panel needs is written before the request is selected, because
    // selecting it makes the panel read the store.
    let project = rc_context.project.read_only();

    set_stored_value(project, request.id(), RequestFieldKind::Url, &url);
    set_stored_value(project, request.id(), RequestFieldKind::Method, request.method());
    set_stored_value(
        project,
        request.id(),
        RequestFieldKind::Headers,
        &parsed_request
            .headers
            .iter()
            .map(|(name, value)| format!("{}:{}", name, value))
            .collect::<Vec<String>>()
            .join("\n"),
    );

    match parsed_request.body_type {
        CurlBodyType::Multipart => {
            // A file part keeps its part name, filename and the path of the imported
            // command: the browser cannot read that path, so the row still has no bytes
            // and the panel asks for the file again, while the cURL export can reuse the
            // path the user typed.
            let fields = serde_json::to_string(&parsed_request.multipart).unwrap_or_default();
            let files = stored_file_rows_json(
                &parsed_request
                    .files
                    .iter()
                    .map(|file| (file.name.clone(), file.filename.clone(), file.path.clone()))
                    .collect::<Vec<(String, String, String)>>(),
            );
            set_stored_value(project, request.id(), RequestFieldKind::BodyMultipart, &fields);
            if let Ok(files) = files {
                set_stored_value(project, request.id(), RequestFieldKind::MultipartFiles, &files);
            }
            set_stored_value(project, request.id(), RequestFieldKind::Body, "");
            set_stored_value(
                project,
                request.id(),
                RequestFieldKind::BodyType,
                &RequestBodyKind::Multipart.to_string(),
            );
        }
        CurlBodyType::Form => {
            let form = serde_json::to_string(&parsed_request.form).unwrap_or_default();
            set_stored_value(project, request.id(), RequestFieldKind::BodyFormencoded, &form);
            set_stored_value(project, request.id(), RequestFieldKind::Body, "");
            set_stored_value(
                project,
                request.id(),
                RequestFieldKind::BodyType,
                &RequestBodyKind::Formencoded.to_string(),
            );
        }
        body_type => {
            set_stored_value(project, request.id(), RequestFieldKind::Body, &parsed_request.body);
            set_stored_value(
                project,
                request.id(),
                RequestFieldKind::BodyType,
                &match body_type {
                    CurlBodyType::Json => RequestBodyKind::Json,
                    CurlBodyType::Xml => RequestBodyKind::Xml,
                    _ => RequestBodyKind::Text,
                }
                .to_string(),
            );
        }
    }

    set_requests.write().push(RwSignal::new(request.clone()));
    set_stored_requests_ids(project, &requests.read_untracked());
    rc_context.request.set(request);
}
