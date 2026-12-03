use gloo_net::http::Request;
use model::restclient::rest_client_request::RestClientRequest;
use model::restclient::rest_client_response::{RestClientResponse, RestClientResponseBody};
use std::cell::RefCell;
use url::Url;
use web_sys::{AbortController, AbortSignal};

use crate::domain::wsdl::MAX_WSDL_BYTES;
use crate::domain::wsdl::parser::parse_wsdl;
use crate::domain::wsdl::store::persist_file;
use crate::domain::wsdl::types::WsdlImportResult;
use crate::domain::wsdl::util::DEFAULT_USER_AGENT;

/// A document is read with `GET`: a metadata endpoint hands the WSDL out on that method
/// only, and `POST` there is answered with an error page instead of the document.
const WSDL_FETCH_METHOD: &str = "GET";

// Requests that can still be stopped. A browser controller belongs to one thread, so
// it is kept here and the page only carries the token it was stored under.
thread_local! {
    static PENDING: RefCell<Vec<Option<AbortController>>> = const { RefCell::new(Vec::new()) };
}

/// Registers a request that can be cancelled and returns its token; `0` means the
/// browser offered no controller, so the request simply cannot be stopped.
pub fn begin_abort() -> u32 {
    match AbortController::new() {
        Ok(controller) => PENDING.with(|pending| {
            let mut pending = pending.borrow_mut();
            pending.push(Some(controller));
            pending.len() as u32
        }),
        Err(_) => 0,
    }
}

/// The signal to hand to a fetch of `token`; `None` when there is nothing to cancel.
pub fn signal_of(token: u32) -> Option<AbortSignal> {
    PENDING.with(|pending| {
        pending
            .borrow()
            .get(token.checked_sub(1)? as usize)
            .and_then(|slot| slot.as_ref())
            .map(|controller| controller.signal())
    })
}

/// Stops the request of `token`; an already finished one does nothing.
pub fn cancel_abort(token: u32) {
    PENDING.with(|pending| {
        let index = match token.checked_sub(1) {
            Some(index) => index as usize,
            None => return,
        };

        if let Some(Some(controller)) = pending.borrow().get(index) {
            controller.abort();
        }
    });
}

/// Forgets the request of `token`, whether it finished, failed or was cancelled.
pub fn end_abort(token: u32) {
    PENDING.with(|pending| {
        let index = match token.checked_sub(1) {
            Some(index) => index as usize,
            None => return,
        };

        if let Some(slot) = pending.borrow_mut().get_mut(index) {
            *slot = None;
        }
    });
}

/// Reads a WSDL document through the REST proxy: the browser cannot fetch another
/// origin itself, so the same `/rest_client_send` endpoint the REST client uses.
///
/// An aborted fetch reports no useful message of its own; the caller knows whether it
/// stopped the download itself and turns that into the sentence the user sees.
pub async fn fetch_wsdl(url: &Url, token: u32) -> Result<String, String> {
    let request = RestClientRequest::default()
        .with_method(WSDL_FETCH_METHOD.to_owned())
        .with_url(url.as_str().to_owned())
        .with_headers(vec![("User-Agent".to_owned(), DEFAULT_USER_AGENT.to_owned())]);

    let builder = Request::post("/rest_client_send");
    let builder = match signal_of(token) {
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
        return Err(format!("http: {}", response.status()));
    }

    let payload =
        response.json::<RestClientResponse>().await.map_err(|error| format!("network: {error}"))?;

    if let Some(error) = payload.error() {
        return Err(proxy_error_text(error));
    }

    // The proxy hands the target's status over as a number only, and an answer that is
    // not a success is an error page rather than a document: it ends here, so the user
    // does not get a markup complaint about markup the server never meant as XML.
    let status = payload.status_code();
    if status != 0 && !(200..300).contains(&status) {
        return Err(format!("http: {status} {}", status_reason(status)));
    }

    match payload.body() {
        RestClientResponseBody::Text(text) => {
            if text.is_empty() {
                return Err("not-wsdl: the server answered an empty body".to_owned());
            }

            if text.len() > MAX_WSDL_BYTES {
                return Err(format!(
                    "too-large: the WSDL is {} bytes, above the {} MB limit",
                    text.len(),
                    MAX_WSDL_BYTES / (1024 * 1024)
                ));
            }

            // A service that is not a SOAP endpoint, or an address that lost its query,
            // answers a success with a web page. Reading it as markup would complain
            // about tags the parser only met because the document was never XML.
            if starts_with_html(text) {
                return Err("not-wsdl: the server answered an HTML page".to_owned());
            }

            Ok(text.clone())
        }
        _ => Err("not-wsdl: the server answered no text".to_owned()),
    }
}

/// Whether the document opens as a web page rather than as XML, judged from its first
/// tag because that is all the decision needs.
fn starts_with_html(text: &str) -> bool {
    let opened = text.trim_start();
    let head = opened.strip_prefix('\u{feff}').unwrap_or(opened).to_ascii_lowercase();
    head.starts_with("<!doctype html") || head.starts_with("<html")
}

/// The phrase of the codes a metadata endpoint answers with; anything else is described
/// by what it means for the import rather than by an invented name.
fn status_reason(code: u16) -> &'static str {
    match code {
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        410 => "Gone",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "without a WSDL document",
    }
}

/// The proxy reports an unreachable server as its own error text; it has no exception
/// object to hand over, so the message becomes the detail of the localized sentence.
fn proxy_error_text(error: &str) -> String {
    let lowered = error.to_lowercase();
    if lowered.contains("timed out") || lowered.contains("timeout") {
        return format!("timeout: {error}");
    }
    if lowered.contains("error sending") || lowered.contains("connect") || lowered.contains("dns") {
        return format!("connect: {error}");
    }
    format!("network: {error}")
}

/// Fetches, parses and stores a WSDL document under a project.
pub async fn import_wsdl(
    project_id: &str,
    url: &Url,
    token: u32,
    reset_templates: bool,
) -> Result<WsdlImportResult, String> {
    let source = fetch_wsdl(url, token).await?;
    let parsed = parse_wsdl(&source)?;
    persist_file(project_id, url, &source, &parsed, reset_templates).await
}
