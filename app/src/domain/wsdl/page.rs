use std::time::Duration;

use gloo_net::http::Request;
use leptos::html::Div;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_use_fn_debounce_throttle::use_debounce_fn_with_arg;
use model::restclient::rest_client_request::RestClientRequest;
use model::restclient::rest_client_response::{RestClientResponse, RestClientResponseBody};

use crate::common::local_store::{get_local_store_value, set_local_store_value};
use crate::common::ui_utils::{copy_to_clipboard, paste_from_clipboard, save_file_to_disk};
use crate::components::layout::drag_splitter::DragSplitter;
use crate::components::layout::message_banner::{Messages, show_error, show_info};
use crate::domain::wsdl::FETCH_TIMEOUT_SECONDS;
use crate::domain::wsdl::context::{
    PendingOverwrite, REQUEST_TAB_XML, RESPONSE_TAB_XML, StopReason, WsdlContext,
};
use crate::domain::wsdl::import::{begin_abort, cancel_abort, end_abort, fetch_wsdl};
use crate::domain::wsdl::parser::parse_wsdl;
use crate::domain::wsdl::store;
use crate::domain::wsdl::types::{HeaderItem, HeaderRow, WsdlOperationDetail, WsdlOperationInput};
use crate::domain::wsdl::ui::explorer::WsdlExplorer;
use crate::domain::wsdl::ui::operation::{
    WsdlOperationUrlBar, WsdlRequestPanel, WsdlResponsePanel,
};
use crate::domain::wsdl::ui::overlays::WsdlDialog;
use crate::domain::wsdl::util::{
    SOAP_METHOD, build_envelope, build_raw_request, editable_for_save, file_operations,
    normalize_rest_url, operation_branch, select_endpoint, status_line, version_of, visible_files,
};
use crate::i18n::*;
use crate::{wsdl_error_line, wsdl_warning_line};

type WsdlI18n = leptos_i18n::I18nContext<crate::i18n::Locale>;

const ACTIVE_PROJECT_KEY: &str = "wsdl.activeProject";
const ACTIVE_OPERATION_KEY: &str = "wsdl.activeOperation";
const DEFAULT_PROJECT_NAME: &str = "WSDL project";

#[component]
pub fn WsdlPage() -> impl IntoView {
    let i18n = use_i18n();
    let messages = use_context::<Messages>().expect("Failed get messages context");
    let wsdl = WsdlContext::new();
    provide_context(wsdl);

    let explorer_ref = NodeRef::<Div>::new();
    let right_ref = NodeRef::<Div>::new();
    let request_ref = NodeRef::<Div>::new();
    let response_ref = NodeRef::<Div>::new();

    load_store(i18n, wsdl, messages);
    watch_project(i18n, wsdl, messages);
    watch_operation(i18n, wsdl, messages);

    let save_state = use_debounce_fn_with_arg(
        move |input: WsdlOperationInput| {
            spawn_local(async move {
                if let Err(error) = store::save_operation_state(&input).await {
                    show_error(error, messages);
                }
            });
        },
        450.0,
    );
    watch_request(wsdl, move |input| {
        let _ = save_state(input);
    });

    let on_import = Callback::new(move |()| import_from_clipboard(i18n, wsdl, messages));
    let on_cancel_import = Callback::new(move |()| stop_request(&wsdl, StopReason::Cancelled));
    let on_execute = Callback::new(move |()| execute(i18n, wsdl, messages));
    let on_abort = Callback::new(move |()| stop_request(&wsdl, StopReason::Cancelled));
    let on_reset_template = Callback::new(move |()| wsdl.pending_reset.set(true));

    let on_copy_response = Callback::new(move |()| {
        copy_to_clipboard(&wsdl.response_body.get_untracked());
        show_info(t_string!(i18n, wsdl_response_copied).to_owned(), messages);
    });

    let on_download_response = Callback::new(move |()| {
        let name = wsdl
            .detail
            .get_untracked()
            .map(|detail| detail.name)
            .unwrap_or_else(|| "response".to_owned());

        let body = wsdl.response_body.get_untracked();

        if let Err(error) = save_file_to_disk(body.into_bytes(), &format!("{name}.xml"), "text/xml")
        {
            show_error(error, messages);
        }
    });

    let on_create_project = Callback::new(move |name: String| create_project(wsdl, name, messages));
    let on_rename_project =
        Callback::new(move |(id, name): (String, String)| rename_project(wsdl, id, name));
    let on_delete_project =
        Callback::new(move |id: String| delete_project(i18n, wsdl, id, messages));

    let on_copy_url = Callback::new(move |url: String| {
        copy_to_clipboard(&url);
        show_info(t_string!(i18n, wsdl_url_copied).to_owned(), messages);
    });

    let on_refresh = Callback::new(move |file_id: String| {
        let url = wsdl
            .files
            .get_untracked()
            .iter()
            .find(|file| file.id == file_id)
            .map(|file| file.source_url.clone())
            .unwrap_or_default();

        import_url(i18n, wsdl, url, ImportChoice::Ask, messages);
    });

    let on_delete_file = Callback::new(move |id: String| delete_file(i18n, wsdl, id, messages));

    let on_execute_file =
        Callback::new(move |file_id: String| execute_file(i18n, wsdl, file_id, messages));

    let dialog_message = move || {
        if wsdl.pending_reset.get() {
            t_string!(i18n, wsdl_reset_confirm).to_owned()
        } else {
            t_string!(i18n, wsdl_refresh_overwrite).to_owned()
        }
    };

    let on_dialog_confirm = Callback::new(move |()| {
        if wsdl.pending_reset.get() {
            wsdl.pending_reset.set(false);
            reset_template(&wsdl);
            return;
        }

        if let Some(pending) = wsdl.pending_overwrite.get_untracked() {
            wsdl.pending_overwrite.set(None);
            import_url(i18n, wsdl, pending.url, ImportChoice::ResetTemplates, messages);
        }
    });
    // «Нет» fetches again too; only the bodies the user wrote stay as they are.
    let on_dialog_keep = Callback::new(move |()| {
        if let Some(pending) = wsdl.pending_overwrite.get_untracked() {
            wsdl.pending_overwrite.set(None);
            import_url(i18n, wsdl, pending.url, ImportChoice::KeepTemplates, messages);
        }
    });
    let on_dialog_cancel = Callback::new(move |()| {
        wsdl.pending_reset.set(false);
        wsdl.pending_overwrite.set(None);
    });

    view! {
        <div class="flex min-h-0 w-full flex-1 px-3 pb-3 pt-3 text-[15px]">
            <WsdlExplorer
                node_ref=explorer_ref
                on_create_project=on_create_project
                on_rename_project=on_rename_project
                on_delete_project=on_delete_project
                on_execute_file=on_execute_file
                on_copy_url=on_copy_url
                on_refresh=on_refresh
                on_delete_file=on_delete_file
                on_import=on_import
                on_cancel_import=on_cancel_import
            />

            <DragSplitter
                class_name="hidden md:block".to_owned()
                target_ref=explorer_ref
                second_target_ref=right_ref
                local_store_prop_name=move || "wsdl_explorer_width".to_owned()
                min_ratio={10.0}
                max_ratio={83.0}
                default_ratio={16.0}
                allow_hidden=true
            />

            <div node_ref=right_ref class="flex min-h-0 min-w-0 flex-1 flex-col">
                <div class="flex min-h-0 flex-1 flex-col gap-2"
                    class:hidden=move || wsdl.operation_id.get().is_empty()>
                    <WsdlOperationUrlBar on_execute=on_execute on_abort=on_abort />

                    <div class="flex min-h-0 flex-1 flex-col gap-2 md:flex-row md:gap-0">
                        <WsdlRequestPanel
                            request_ref
                            on_reset_template=on_reset_template
                        />

                        <DragSplitter
                            class_name="hidden md:block".to_owned()
                            target_ref=request_ref
                            second_target_ref=response_ref
                            local_store_prop_name=move || {
                                store::layout_key(&wsdl.operation_id.get())
                            }
                            min_ratio={10.0}
                            max_ratio={90.0}
                            default_ratio={50.0}
                        />

                        <WsdlResponsePanel
                            response_ref
                            on_copy=on_copy_response
                            on_download=on_download_response
                        />
                    </div>
                </div>

                <div class="fade-in flex min-h-0 flex-1 items-center justify-center rounded-lg border border-line bg-surface px-6 text-center shadow-panel"
                    class:hidden=move || !wsdl.operation_id.get().is_empty()>
                    <p class="text-[15px] font-semibold text-ink-muted">{t!(i18n, wsdl_select_operation)}</p>
                </div>
            </div>

            <Show when=move || wsdl.pending_overwrite.get().is_some() || wsdl.pending_reset.get()>
                {move || {
                    // The reset question has nothing to keep: only a re-import offers to fetch
                    // again without rewriting the bodies the user wrote.
                    let offers_keep = !wsdl.pending_reset.get();

                    view! {
                        <WsdlDialog
                            message=dialog_message
                            offers_keep=offers_keep
                            on_confirm=on_dialog_confirm
                            on_keep=on_dialog_keep
                            on_cancel=on_dialog_cancel
                        />
                    }
                }}
            </Show>
        </div>
    }
}

// ---------------------------------------------------------------- loading

fn load_store(i18n: WsdlI18n, wsdl: WsdlContext, messages: Messages) {
    // Both values are read before anything is restored: a restored project runs the
    // resync below, which would otherwise overwrite the operation saved for it.
    let saved_project = get_local_store_value(ACTIVE_PROJECT_KEY, String::new());
    let saved_operation = get_local_store_value(ACTIVE_OPERATION_KEY, String::new());

    spawn_local(async move {
        match store::list_projects().await {
            Ok(projects) => {
                if wsdl.project_id.get_untracked().is_empty()
                    && projects.iter().any(|project| project.id == saved_project)
                {
                    wsdl.project_id.set(saved_project.clone());
                }

                wsdl.projects.set(projects);
            }
            Err(error) => show_error(error, messages),
        }

        match store::list_files().await {
            Ok(files) => wsdl.files.set(files),
            Err(error) => show_error(error, messages),
        }

        // Reopen where the user left off: a row of a deleted file is replaced by the
        // first operation the view holds, so the panel is never left empty by accident.
        let files = wsdl.files.get_untracked();
        let owner = files
            .iter()
            .find(|file| file_operations(file).any(|operation| operation.id == saved_operation));

        if let Some(file) = owner {
            // Opening the row first: switching the project below then keeps it, because
            // the file is visible in the project it belongs to.
            wsdl.operation_id.set(saved_operation);

            let project_id = wsdl.project_id.get_untracked();
            if !project_id.is_empty() && file.project_id != project_id {
                wsdl.project_id.set(file.project_id.clone());
            }
        } else {
            resync_selection(i18n, wsdl, messages);
        }
    });
}

/// The project the tree lists, remembered so the view returns to it on the next visit.
fn watch_project(i18n: WsdlI18n, wsdl: WsdlContext, messages: Messages) {
    Effect::watch(
        move || wsdl.project_id.get(),
        move |project_id, prev, _| {
            if prev.is_some_and(|previous| previous == project_id) {
                return;
            }

            set_local_store_value(ACTIVE_PROJECT_KEY, project_id);

            resync_selection(i18n, wsdl, messages);
        },
        false,
    );
}

/// Opening an operation reads its file again: templates, endpoints and the mandatory
/// headers all come from the document, never from what was kept in the panel.
fn watch_operation(i18n: WsdlI18n, wsdl: WsdlContext, messages: Messages) {
    Effect::watch(
        move || wsdl.operation_id.get(),
        move |operation_id, prev, _| {
            if prev.is_some_and(|previous| previous == operation_id) {
                return;
            }

            set_local_store_value(ACTIVE_OPERATION_KEY, operation_id);

            if operation_id.is_empty() {
                wsdl.detail.set(None);
                return;
            }

            // Opening a row opens the branches above it, so the selection is visible.
            if let Some((file_id, service_id)) = operation_branch(operation_id) {
                let mut expanded = wsdl.expanded.write();
                expanded.insert(file_id, true);
                expanded.insert(service_id, true);
            }

            load_operation(i18n, wsdl, operation_id.clone(), messages);
        },
        false,
    );
}

/// Reads the row of one operation and shows it when the read is still the newest one,
/// then runs the call the file menu asked for.
fn load_operation(i18n: WsdlI18n, wsdl: WsdlContext, operation_id: String, messages: Messages) {
    let token = wsdl.detail_token.get_untracked() + 1;
    wsdl.detail_token.set(token);

    spawn_local(async move {
        match store::operation_detail(&operation_id).await {
            Ok(detail) if wsdl.detail_token.get_untracked() == token => {
                apply_detail(&wsdl, detail);

                if wsdl.pending_execute.get_untracked() {
                    wsdl.pending_execute.set(false);
                    execute(i18n, wsdl, messages);
                }
            }
            Ok(_) => {}
            Err(error) if wsdl.detail_token.get_untracked() == token => {
                wsdl.pending_execute.set(false);
                wsdl.detail.set(None);
                show_error(error, messages);
            }
            Err(_) => {}
        }
    });
}

/// Points the panel at `operation_id`, re-reading the row even when it was already open:
/// a re-import rewrote it, so its template may have moved.
fn select_operation(i18n: WsdlI18n, wsdl: WsdlContext, operation_id: String, messages: Messages) {
    if wsdl.operation_id.get_untracked() == operation_id {
        load_operation(i18n, wsdl, operation_id, messages);
        return;
    }

    wsdl.operation_id.set(operation_id);
}

/// The row the view shows once the open one cannot be: the first operation of the tree,
/// so switching projects or deleting a file never leaves an empty panel behind.
fn resync_selection(i18n: WsdlI18n, wsdl: WsdlContext, messages: Messages) {
    let files = wsdl.files.get_untracked();
    let shown = visible_files(&wsdl.project_id.get_untracked(), &files);
    let opened = wsdl.operation_id.get_untracked();

    if !opened.is_empty()
        && shown.iter().any(|file| file_operations(file).any(|operation| operation.id == opened))
    {
        return;
    }

    match shown
        .iter()
        .find_map(|file| file_operations(file).next().map(|operation| operation.id.clone()))
    {
        Some(operation_id) => select_operation(i18n, wsdl, operation_id, messages),
        None => wsdl.operation_id.set(String::new()),
    }
}

fn apply_detail(wsdl: &WsdlContext, detail: WsdlOperationDetail) {
    let state = detail.state.clone();
    let endpoint_id = select_endpoint(&detail.endpoints, &state.endpoint_id)
        .map(|endpoint| endpoint.id.clone())
        .unwrap_or_default();

    wsdl.detail.set(Some(detail.clone()));
    wsdl.endpoint_id.set(endpoint_id);
    wsdl.xml_body.set(state.request_body.clone());
    wsdl.save_response.set(state.save_response);
    wsdl.user_headers.set(HeaderItem::from_rows(&editable_for_save(
        &detail.soap_version,
        &detail.soap_action,
        &state.headers,
    )));

    wsdl.response_body.set(state.response_body.clone());
    wsdl.response_headers.set(state.response_headers.clone());
    wsdl.response_status_line.set(state.response_status_line.clone());
    wsdl.response_status_code.set(status_code_of(&state.response_status_line));
    wsdl.response_size.set(
        (!state.response_body.is_empty() || !state.response_headers.is_empty())
            .then_some(state.response_body.len() as u64),
    );
    wsdl.response_time.set(0);

    wsdl.req_tab.set(REQUEST_TAB_XML);
    wsdl.res_tab.set(RESPONSE_TAB_XML);
}

/// The code inside a stored status line; `0` means no answer was kept.
fn status_code_of(line: &str) -> u16 {
    line.split_whitespace().nth(1).and_then(|code| code.parse::<u16>().ok()).unwrap_or(0)
}

// ---------------------------------------------------------------- request state

fn watch_request(wsdl: WsdlContext, flush: impl Fn(WsdlOperationInput) + Clone + 'static) {
    Effect::watch(
        move || {
            (
                wsdl.operation_id.get(),
                wsdl.endpoint_id.get(),
                wsdl.xml_body.get(),
                HeaderItem::rows(&wsdl.user_headers.read()),
                wsdl.save_response.get(),
            )
        },
        move |next, _prev, _state| {
            if next.0.is_empty() {
                return;
            }

            flush(WsdlOperationInput {
                operation_id: next.0.clone(),
                endpoint_id: next.1.clone(),
                request_body: next.2.clone(),
                headers: next.3.clone(),
                save_response: next.4,
            });
        },
        false,
    );
}

fn reset_template(wsdl: &WsdlContext) {
    if let Some(detail) = wsdl.detail.get_untracked() {
        wsdl.xml_body.set(detail.input_template.clone());
        wsdl.user_headers.set(Vec::new());
        wsdl.endpoint_id.set(detail.state.endpoint_id.clone());
    }
}

// ---------------------------------------------------------------- execution

fn execute(i18n: WsdlI18n, wsdl: WsdlContext, messages: Messages) {
    if wsdl.running.get() || wsdl.importing.get() {
        return;
    }

    let Some(detail) = wsdl.detail.get_untracked() else {
        return;
    };

    let endpoint = wsdl.endpoint_url();
    if endpoint.is_empty() {
        show_error(t_string!(i18n, wsdl_no_url_error).to_owned(), messages);
        return;
    }

    let body_fragment = wsdl.xml_body.get_untracked();
    // An operation whose schema produced a template must not go out empty; an operation
    // with no input element sends an empty Body on purpose.
    if body_fragment.trim().is_empty() && !detail.input_template.trim().is_empty() {
        show_error(t_string!(i18n, wsdl_empty_body_error).to_owned(), messages);
        return;
    }

    let version = version_of(&detail.endpoints, &wsdl.endpoint_id.get_untracked());
    let user_rows = HeaderItem::rows(&wsdl.user_headers.read_untracked());
    let raw_request =
        build_raw_request(&endpoint, &version, &detail.soap_action, &user_rows, &body_fragment);

    send_call(i18n, wsdl, endpoint, build_envelope(&body_fragment), raw_request, detail.id);
}

/// Posts the finished envelope through the proxy and shows whatever comes back.
fn send_call(
    i18n: WsdlI18n,
    wsdl: WsdlContext,
    endpoint: String,
    envelope: String,
    raw_request: String,
    operation_id: String,
) {
    let messages = use_context::<Messages>().expect("Failed get messages context");

    // The proxy forwards only what the request carries, so the rows the binding
    // mandates are part of it: without `Content-Type` and `SOAPAction` the endpoint
    // refuses the envelope, and SOAP 1.2 keeps its action inside `Content-Type`.
    let headers = wsdl.merged_headers().into_iter().map(|row| (row.name, row.value)).collect();

    let request = RestClientRequest::default()
        .with_method(SOAP_METHOD.to_owned())
        .with_url(endpoint)
        .with_headers(headers)
        .with_body(envelope);

    let token = begin_abort();

    wsdl.stop_reason.set(StopReason::Running);
    wsdl.abort.set(token);
    wsdl.running.set(true);
    wsdl.res_tab.set(RESPONSE_TAB_XML);

    let started = web_sys::js_sys::Date::now();

    spawn_local(async move {
        // A template in the envelope or a user header is expanded by the proxy, which
        // needs the plain half from the page; a name stored nowhere is reported here,
        // where the request is still at hand, with the same sentence the REST client uses.
        let request = match crate::common::global_vars::attach_plain_values(&request).await {
            Ok(request) => request,
            Err(error) => {
                report_failure(
                    wsdl,
                    i18n,
                    &crate::common::global_vars::describe_var_error(i18n, &error),
                    messages,
                );
                return;
            }
        };

        let sent = send(&request, token).await;

        end_abort(token);
        wsdl.abort.set(0);
        wsdl.running.set(false);

        let elapsed = (web_sys::js_sys::Date::now() - started) as u64;

        match sent {
            Ok(payload) => match payload.error() {
                Some(error) => report_failure(
                    wsdl,
                    i18n,
                    &stopped_text(&wsdl, format!("network: {error}")),
                    messages,
                ),
                None => show_response(
                    wsdl,
                    i18n,
                    &operation_id,
                    &raw_request,
                    payload,
                    elapsed,
                    messages,
                ),
            },
            Err(error) => match error.strip_prefix("vars:") {
                // A refused variable is a sentence of its own, not a network failure.
                Some(code) => {
                    let error = crate::common::global_vars::VarError::parse(code);
                    report_failure(
                        wsdl,
                        i18n,
                        &crate::common::global_vars::describe_var_error(i18n, &error),
                        messages,
                    );
                }
                None => report_failure(wsdl, i18n, &stopped_text(&wsdl, error), messages),
            },
        }
    });
}

async fn send(request: &RestClientRequest, token: u32) -> Result<RestClientResponse, String> {
    let builder = Request::post("/rest_client_send");
    let builder = match crate::domain::wsdl::import::signal_of(token) {
        Some(signal) => builder.abort_signal(Some(&signal)),
        None => builder,
    };

    let response = builder
        .json(&request)
        .map_err(|error| format!("network: {error}"))?
        .send()
        .await
        .map_err(|error| format!("network: {error}"))?;

    if !response.ok() {
        // A refused request answers with a code such as `unknown-var:token` rather than
        // with a response object; reading it as an answer would show an empty success.
        // The caller localizes the code, because this helper has no page context.
        let code = response.text().await.unwrap_or_default();
        return Err(format!("vars:{code}"));
    }

    response.json::<RestClientResponse>().await.map_err(|error| format!("network: {error}"))
}

fn show_response(
    wsdl: WsdlContext,
    i18n: WsdlI18n,
    operation_id: &str,
    raw_request: &str,
    payload: RestClientResponse,
    elapsed: u64,
    messages: Messages,
) {
    // A file the endpoint sent instead of markup has no text to show: the proxy hands
    // only its name, so the answer stays empty and the download of the endpoint is the
    // way to get it, exactly as the REST client reads an attachment.
    let body = match payload.body() {
        RestClientResponseBody::Text(text) => text.clone(),
        RestClientResponseBody::Attachment(file_name) => {
            show_info(
                t_display!(i18n, wsdl_binary_response, name = file_name.clone()).to_string(),
                messages,
            );
            String::new()
        }
        RestClientResponseBody::Image | RestClientResponseBody::None => String::new(),
    };

    let status_code = payload.status_code();
    let line = status_line(status_code);
    let headers: Vec<HeaderRow> =
        payload.headers().iter().map(|(name, value)| HeaderRow::new(name, value)).collect();

    wsdl.response_body.set(body.clone());
    wsdl.response_headers.set(headers.clone());
    wsdl.response_status_line.set(line.clone());
    wsdl.response_status_code.set(status_code);
    wsdl.response_size.set(payload.size().or_else(|| Some(body.len() as u64)));
    wsdl.response_time.set(elapsed);

    // Only a text answer is worth keeping: a stored file name would replace the last body.
    if !wsdl.save_response.get_untracked() || body.is_empty() {
        return;
    }

    let operation_id = operation_id.to_owned();
    // The server hands back the dump of the request it actually sent: plain variables are
    // expanded and secure ones are masked there. The page-built preview still carries the
    // templates, so it is only the fallback for a proxy that sent no dump.
    let raw_request = if payload.request_raw().is_empty() {
        raw_request.to_owned()
    } else {
        payload.request_raw().to_owned()
    };

    spawn_local(async move {
        if let Err(error) =
            store::store_response(&operation_id, &body, &headers, &raw_request, &line).await
        {
            show_error(error, messages);
        }
    });
}

/// A call that ended without an answer leaves nothing behind, and a stop the user asked
/// for reports itself as an aborted request rather than as a broken server.
fn report_failure(wsdl: WsdlContext, i18n: WsdlI18n, error: &str, messages: Messages) {
    wsdl.response_body.set(String::new());
    wsdl.response_headers.set(Vec::new());
    wsdl.response_status_line.set(String::new());
    wsdl.response_status_code.set(0);
    wsdl.response_size.set(None);
    wsdl.response_time.set(0);

    if wsdl.stop_reason.get_untracked() == StopReason::Cancelled {
        show_info(t_string!(i18n, wsdl_request_aborted).to_owned(), messages);
    } else {
        show_error(error.to_owned(), messages);
    }
}

/// Stops the download or the call in flight and remembers why, so its failure reads as
/// a cancellation instead of a broken server.
fn stop_request(wsdl: &WsdlContext, reason: StopReason) {
    let token = wsdl.abort.get_untracked();
    if token == 0 {
        return;
    }

    wsdl.stop_reason.set(reason);
    cancel_abort(token);
}

/// The message of a request that ended without an answer: the reason the page set wins
/// over the browser's own wording.
fn stopped_text(wsdl: &WsdlContext, error: String) -> String {
    match wsdl.stop_reason.get_untracked() {
        StopReason::Running => error,
        StopReason::Timeout => "timeout: the download did not finish".to_owned(),
        StopReason::Cancelled => "cancelled".to_owned(),
    }
}

// ---------------------------------------------------------------- import

fn import_from_clipboard(i18n: WsdlI18n, wsdl: WsdlContext, messages: Messages) {
    if wsdl.importing.get_untracked() {
        return;
    }

    spawn_local(async move {
        let raw = match paste_from_clipboard().await {
            Some(text) => text,
            None => {
                show_error(t_string!(i18n, wsdl_err_clipboard_missing).to_owned(), messages);
                return;
            }
        };

        match normalize_rest_url(&raw) {
            Ok(url) => import_url(i18n, wsdl, url.to_string(), ImportChoice::Ask, messages),
            Err(error) => {
                show_error(wsdl_error_line!(i18n, &format!("not-url: {error}")), messages)
            }
        }
    });
}

/// What a re-import of an already stored URL does with the bodies the user wrote.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportChoice {
    /// Keep them, asking first when the dialog has to appear.
    Ask,
    /// Fetch again and keep them without another word.
    KeepTemplates,
    /// Fetch again and rewrite them from the freshly generated templates.
    ResetTemplates,
}

/// Reads a document from `url` and stores it under the active project. A URL already
/// imported there is replaced only after the edited templates were confirmed away.
fn import_url(
    i18n: WsdlI18n,
    wsdl: WsdlContext,
    url: String,
    choice: ImportChoice,
    messages: Messages,
) {
    // An empty project is the no-project view: the file is stored without one and shows
    // up in that view, which lists every file the store holds.
    let project_id = wsdl.project_id.get_untracked();

    let parsed_url = match normalize_rest_url(&url) {
        Ok(parsed) => parsed,
        Err(error) => {
            show_error(wsdl_error_line!(i18n, &format!("not-url: {error}")), messages);
            return;
        }
    };

    let token = begin_abort();

    wsdl.stop_reason.set(StopReason::Running);
    wsdl.abort.set(token);
    wsdl.importing.set(true);

    set_timeout(
        move || stop_request(&wsdl, StopReason::Timeout),
        Duration::from_secs(FETCH_TIMEOUT_SECONDS as u64),
    );

    spawn_local(async move {
        let fetched = fetch_wsdl(&parsed_url, token).await;

        end_abort(token);
        wsdl.abort.set(0);
        wsdl.importing.set(false);

        let (source, parsed) = match fetched {
            Err(error) => {
                wsdl.pending_overwrite.set(None);
                show_error(wsdl_error_line!(i18n, &stopped_text(&wsdl, error)), messages);
                return;
            }
            Ok(source) => match parse_wsdl(&source) {
                Ok(parsed) => (source, parsed),
                Err(error) => {
                    wsdl.pending_overwrite.set(None);
                    show_error(wsdl_error_line!(i18n, &error), messages);
                    return;
                }
            },
        };

        if parsed.services.is_empty() {
            wsdl.pending_overwrite.set(None);
            show_error(wsdl_error_line!(i18n, "no-operations:"), messages);
            return;
        }

        let existing = wsdl
            .files
            .get_untracked()
            .iter()
            .find(|file| file.project_id == project_id && file.source_url == parsed_url.as_str())
            .cloned();

        if let Some(file) = existing
            && choice == ImportChoice::Ask
            && store::edited_templates_count(&file.id).await.unwrap_or(0) > 0
        {
            wsdl.pending_overwrite.set(Some(PendingOverwrite {
                file_id: file.id,
                url: parsed_url.as_str().to_owned(),
            }));
            return;
        }

        match store::persist_file(
            &project_id,
            &parsed_url,
            &source,
            &parsed,
            choice == ImportChoice::ResetTemplates,
        )
        .await
        {
            Ok(result) => {
                wsdl.pending_overwrite.set(None);

                if let Err(error) = reload_files(&wsdl).await {
                    show_error(error, messages);
                }

                let message = if !result.reimported {
                    t_display!(i18n, wsdl_imported, name = result.summary.name.clone()).to_string()
                } else if choice == ImportChoice::ResetTemplates {
                    t_string!(i18n, wsdl_reimported_reset).to_owned()
                } else {
                    t_string!(i18n, wsdl_reimported).to_owned()
                };

                let warnings = result
                    .warnings
                    .iter()
                    .map(|warning| wsdl_warning_line!(i18n, warning))
                    .collect::<Vec<_>>()
                    .join("\n");

                if warnings.is_empty() {
                    show_info(message, messages);
                } else {
                    show_info(format!("{message}\n{warnings}"), messages);
                }

                // A new file is what the user asked for, so the panel opens its first
                // operation. A re-import keeps the open one: the ids are name-derived, so
                // it usually survives and only its template or body may have moved.
                let operations = file_operations(&result.summary)
                    .map(|operation| operation.id.clone())
                    .collect::<Vec<_>>();

                let opened = wsdl.operation_id.get_untracked();

                if result.reimported && operations.contains(&opened) {
                    load_operation(i18n, wsdl, opened, messages);
                } else if let Some(first) = operations.first() {
                    select_operation(i18n, wsdl, first.clone(), messages);
                } else {
                    resync_selection(i18n, wsdl, messages);
                }
            }
            Err(error) => {
                wsdl.pending_overwrite.set(None);
                show_error(error, messages);
            }
        }
    });
}

async fn reload_files(wsdl: &WsdlContext) -> Result<(), String> {
    wsdl.files.set(store::list_files().await?);
    Ok(())
}

fn delete_file(i18n: WsdlI18n, wsdl: WsdlContext, id: String, messages: Messages) {
    spawn_local(async move {
        if let Err(error) = store::delete_file(&id).await {
            show_error(error, messages);
            return;
        }

        wsdl.deleting_file.set(String::new());

        match reload_files(&wsdl).await {
            Ok(()) => {
                resync_selection(i18n, wsdl, messages);
                show_info(t_string!(i18n, wsdl_file_deleted).to_owned(), messages);
            }
            Err(error) => show_error(error, messages),
        }
    });
}

// ---------------------------------------------------------------- projects

fn create_project(wsdl: WsdlContext, name: String, messages: Messages) {
    let name = if name.trim().is_empty() {
        DEFAULT_PROJECT_NAME.to_owned()
    } else {
        name.trim().to_owned()
    };

    spawn_local(async move {
        match store::create_project(&name).await {
            Ok(project) => {
                let mut projects = wsdl.projects.get_untracked();
                projects.push(project.clone());
                wsdl.projects.set(projects);
                wsdl.project_id.set(project.id);
            }
            Err(error) => show_error(error, messages),
        }
    });
}

fn rename_project(wsdl: WsdlContext, id: String, name: String) {
    let messages = use_context::<Messages>().expect("Failed get messages context");

    spawn_local(async move {
        if let Err(error) = store::rename_project(&id, &name).await {
            show_error(error, messages);
            return;
        }

        let mut projects = wsdl.projects.get_untracked();
        for project in projects.iter_mut() {
            if project.id == id {
                project.name = name.clone();
            }
        }
        wsdl.projects.set(projects);
    });
}

fn delete_project(i18n: WsdlI18n, wsdl: WsdlContext, id: String, messages: Messages) {
    spawn_local(async move {
        if let Err(error) = store::delete_project(&id).await {
            show_error(error, messages);
            return;
        }

        let projects: Vec<_> =
            wsdl.projects.get_untracked().into_iter().filter(|project| project.id != id).collect();
        wsdl.projects.set(projects);

        if wsdl.project_id.get_untracked() == id {
            wsdl.project_id.set(String::new());
        }

        match reload_files(&wsdl).await {
            Ok(()) => {
                resync_selection(i18n, wsdl, messages);
                show_info(t_string!(i18n, wsdl_project_deleted).to_owned(), messages);
            }
            Err(error) => show_error(error, messages),
        }
    });
}

/// The file menu's Execute: the operation the panel has open in that file, else its first.
/// The call waits for the row to be read, so the envelope comes from the document.
fn execute_file(i18n: WsdlI18n, wsdl: WsdlContext, file_id: String, messages: Messages) {
    if wsdl.running.get_untracked() || wsdl.importing.get_untracked() {
        return;
    }

    let Some(file) = wsdl.files.get_untracked().into_iter().find(|item| item.id == file_id) else {
        return;
    };

    let opened = wsdl.operation_id.get_untracked();
    let operations =
        file_operations(&file).map(|operation| operation.id.clone()).collect::<Vec<_>>();

    let Some(operation_id) =
        operations.iter().find(|id| **id == opened).or_else(|| operations.first()).cloned()
    else {
        return;
    };

    wsdl.pending_execute.set(true);
    select_operation(i18n, wsdl, operation_id, messages);
}
