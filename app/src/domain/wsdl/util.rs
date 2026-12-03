use url::Url;

use crate::domain::wsdl::{
    ID_SEPARATOR, SOAP_ENVELOPE_NS, SOAP_VERSION_11, SOAP_VERSION_12,
    types::{HeaderRow, WsdlEndpoint, WsdlFileSummary, WsdlOperation},
};

/// A SOAP call is always a POST to the endpoint of the file.
pub const SOAP_METHOD: &str = "POST";

/// The user agent the raw request preview shows when the user did not set one.
pub const DEFAULT_USER_AGENT: &str = "WebDevUsefulTools Client";

/// An id part is a WSDL name; XML names never contain `:`, so this separator
/// cannot be confused with a name and the parts stay readable.
pub fn service_id(file_id: &str, name: &str) -> String {
    format!("{file_id}{ID_SEPARATOR}{name}")
}

/// The operation id of a service, deterministic for the same reason: a re-import of
/// the same document produces the same ids, so the saved request state survives.
pub fn operation_id(service: &str, name: &str) -> String {
    format!("{service}{ID_SEPARATOR}{name}")
}

/// Every operation of a file in tree order: what the file menu and the selection
/// resync walk, so both see the same row the explorer lists.
pub fn file_operations(file: &WsdlFileSummary) -> impl Iterator<Item = &WsdlOperation> {
    file.services.iter().flat_map(|service| service.operations.iter())
}

/// The file and the service a row of the tree belongs to. Names never contain the
/// separator, so the two first parts of an operation id always identify them.
pub fn operation_branch(operation_id: &str) -> Option<(String, String)> {
    let mut parts = operation_id.splitn(3, ID_SEPARATOR);
    let file = parts.next()?;
    let service = parts.next()?;
    parts.next()?;

    if file.is_empty() || service.is_empty() {
        return None;
    }

    Some((file.to_owned(), service_id(file, service)))
}

/// The files the explorer lists: a chosen project shows its own rows, and the
/// no-project view shows every file the store holds.
pub fn visible_files<'a>(
    project_id: &str,
    files: &'a [WsdlFileSummary],
) -> Vec<&'a WsdlFileSummary> {
    if project_id.is_empty() {
        return files.iter().collect();
    }

    files.iter().filter(|file| file.project_id == project_id).collect()
}

/// True when the value already spells a scheme, which is what decides whether the
/// `http` prefix has to be added before parsing.
fn has_url_scheme(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !matches!(bytes.first(), Some(byte) if byte.is_ascii_alphabetic()) {
        return false;
    }
    let mut index = 1;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b':' {
            return bytes.get(index + 1) == Some(&b'/') && bytes.get(index + 2) == Some(&b'/');
        }
        if !(byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')) {
            return false;
        }
        index += 1;
    }
    false
}

/// Reads a URL the way the REST client reads one: a bare host gets the `http`
/// scheme, anything not http/https or without a host is refused. The messages stay
/// English on the wire; the UI translates them by the `not-url:` prefix.
pub fn normalize_rest_url(raw: &str) -> Result<Url, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter a request URL".to_owned());
    }
    let candidate =
        if has_url_scheme(trimmed) { trimmed.to_owned() } else { format!("http://{trimmed}") };
    let parsed = Url::parse(&candidate).map_err(|error| format!("Invalid URL: {error}"))?;
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Only http and https URLs are supported".to_owned());
    }
    if parsed.host_str().unwrap_or_default().is_empty() {
        return Err("The URL has no host".to_owned());
    }
    Ok(parsed)
}

/// The name the explorer shows for a file: the last path segment of the URL,
/// falling back to the host when the URL ends with a slash.
pub fn display_name(url: &Url) -> String {
    let last = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .unwrap_or_default()
        .trim();
    if last.is_empty() {
        return url.host_str().unwrap_or(url.as_str()).to_owned();
    }
    last.to_owned()
}

/// A `SoapAction` value is quoted exactly once, never doubled, and an empty action
/// stays empty.
pub fn soap_action_for_call(action: &str) -> String {
    if action.is_empty() || action.starts_with('"') {
        return action.to_owned();
    }
    format!("\"{action}\"")
}

/// The rows a binding mandates: 1.1 pins `Content-Type` and `SOAPAction`, 1.2 pins
/// one `Content-Type` carrying the action as an attribute.
pub fn locked_headers(version: &str, action: &str) -> Vec<HeaderRow> {
    let quoted = soap_action_for_call(action);

    if version == SOAP_VERSION_12 {
        let value = if action.is_empty() {
            "application/soap+xml; charset=utf-8".to_owned()
        } else {
            format!("application/soap+xml; charset=utf-8; action={quoted}")
        };
        return vec![HeaderRow::new("Content-Type", &value)];
    }

    vec![
        HeaderRow::new("Content-Type", "text/xml; charset=utf-8"),
        HeaderRow::new("SOAPAction", &quoted),
    ]
}

/// Names of the mandatory rows, lowercased for the case-insensitive clash check.
pub fn locked_header_names(version: &str, action: &str) -> Vec<String> {
    locked_headers(version, action).iter().map(|row| row.name.to_lowercase()).collect()
}

/// Rows written to storage: a blank name never reaches the wire, and a row repeating
/// a mandatory name is dropped rather than duplicated, because the locked rows are
/// recomputed from the file on every load.
pub fn editable_for_save(version: &str, action: &str, rows: &[HeaderRow]) -> Vec<HeaderRow> {
    let names = locked_header_names(version, action);
    rows.iter()
        .filter(|row| {
            !row.name.trim().is_empty() && !names.contains(&row.name.trim().to_lowercase())
        })
        .map(|row| HeaderRow::new(row.name.trim(), &row.value))
        .collect()
}

/// Mandatory rows first, then the user rows in the order they were typed.
pub fn merge_locked_headers(mandatory: &[HeaderRow], user: &[HeaderRow]) -> Vec<HeaderRow> {
    let mut rows = mandatory.to_vec();
    rows.extend(
        user.iter()
            .filter(|row| !row.name.trim().is_empty())
            .map(|row| HeaderRow::new(row.name.trim(), &row.value)),
    );
    rows
}

/// Names are cleaned before the table sees rows, not only on save. A blank name never
/// reaches the wire, but a value typed without a name stays visible so the user can
/// still fix the row.
pub fn normalize_header_rows(rows: &[HeaderRow]) -> Vec<HeaderRow> {
    rows.iter()
        .map(|row| HeaderRow::new(row.name.trim(), &row.value))
        .filter(|row| !row.name.is_empty() || !row.value.trim().is_empty())
        .collect()
}

/// The current endpoint of an operation among the file's endpoints. No id, or an id
/// the operation does not own, means the first endpoint of the file.
pub fn select_endpoint<'a>(
    endpoints: &'a [WsdlEndpoint],
    saved_id: &str,
) -> Option<&'a WsdlEndpoint> {
    if saved_id.is_empty() {
        return endpoints.first();
    }
    endpoints.iter().find(|endpoint| endpoint.id == saved_id).or_else(|| endpoints.first())
}

/// True when the current endpoint is not the file's default one. An unknown id
/// resolved to the first endpoint, so it is not a change.
pub fn endpoint_changed(endpoints: &[WsdlEndpoint], saved_id: &str) -> bool {
    let Some(selected) = select_endpoint(endpoints, saved_id) else {
        return false;
    };
    endpoints.len() > 1 && selected.id != endpoints[0].id
}

/// The SOAP version a call runs under: the version of the selected endpoint, else of
/// the first endpoint, else the WSDL default.
pub fn version_of(
    endpoints: &[crate::domain::wsdl::types::WsdlEndpoint],
    endpoint_id: &str,
) -> String {
    if !endpoint_id.is_empty()
        && let Some(endpoint) = endpoints.iter().find(|endpoint| endpoint.id == endpoint_id)
    {
        return endpoint.soap_version.clone();
    }

    endpoints
        .first()
        .map(|endpoint| endpoint.soap_version.clone())
        .unwrap_or_else(|| SOAP_VERSION_11.to_owned())
}

/// The body fragment the user edits, wrapped into the envelope that goes out. The
/// fragment keeps its own `xmlns` declarations, written verbatim; an operation
/// without an input type sends an empty body.
pub fn build_envelope(body_fragment: &str) -> String {
    let inner = if body_fragment.trim().is_empty() {
        String::new()
    } else {
        format!("\n{}\n", body_fragment.trim())
    };

    format!(
        "<soap:Envelope xmlns:soap=\"{SOAP_ENVELOPE_NS}\"><soap:Body>{inner}</soap:Body></soap:Envelope>"
    )
}

/// The status line a finished call answers with. The browser gives no reason phrase,
/// so the common ones are spelled here and an unknown code keeps the line short.
pub fn status_line(status_code: u16) -> String {
    match reason_phrase(status_code) {
        "" => format!("HTTP/1.1 {status_code}"),
        phrase => format!("HTTP/1.1 {status_code} {phrase}"),
    }
}

fn reason_phrase(status_code: u16) -> &'static str {
    match status_code {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        305 => "Use Proxy",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        422 => "Unprocessable Content",
        423 => "Locked",
        424 => "Failed Dependency",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        510 => "Not Extended",
        511 => "Network Authentication Required",
        _ => "",
    }
}

/// The Raw tab: the same exchange the REST page previews, with the locked and user
/// headers merged and the envelope as the body.
pub fn build_raw_request(
    url: &str,
    version: &str,
    action: &str,
    user_headers: &[HeaderRow],
    body: &str,
) -> String {
    let Ok(parsed) = Url::parse(url) else {
        return format!("{SOAP_METHOD} {url}");
    };

    let mut prepared = normalize_header_rows(user_headers);

    let missing = |name: &str, rows: &[HeaderRow]| {
        !rows.iter().any(|row| row.name.to_lowercase() == name.to_lowercase())
    };

    if missing("user-agent", &prepared) {
        prepared.push(HeaderRow::new("user-agent", DEFAULT_USER_AGENT));
    }
    if missing("accept-encoding", &prepared) {
        prepared.push(HeaderRow::new("accept-encoding", "gzip"));
    }
    if missing("host", &prepared) {
        let port = parsed.port().map(|port| format!(":{port}")).unwrap_or_default();
        prepared.push(HeaderRow::new(
            "host",
            &format!("{}{}", parsed.host_str().unwrap_or_default(), port),
        ));
    }

    let envelope = build_envelope(body);
    if missing("content-length", &prepared) {
        prepared.push(HeaderRow::new("content-length", &envelope.len().to_string()));
    }

    let path = format!(
        "{}{}",
        if parsed.path().is_empty() { "/" } else { parsed.path() },
        parsed.query().map(|query| format!("?{query}")).unwrap_or_default()
    );

    let mut lines = vec![format!("{SOAP_METHOD} {path} HTTP/1.1")];
    for row in merge_locked_headers(&locked_headers(version, action), &prepared) {
        lines.push(format!("{}: {}", row.name, row.value));
    }
    format!("{}\r\n\r\n{envelope}", lines.join("\r\n"))
}

/// The raw HTTP response dump: the status line the server answered with, one header
/// per line, the blank line that separates the headers from the payload, and the body
/// exactly as it arrived — never formatted, never re-encoded. A dump with neither line
/// nor header shows the body alone.
pub fn build_raw_response(status_line: &str, headers: &[HeaderRow], body: &str) -> String {
    let mut lines = Vec::new();
    if !status_line.trim().is_empty() {
        lines.push(status_line.trim().to_owned());
    }
    for row in headers {
        if !row.name.trim().is_empty() {
            lines.push(format!("{}: {}", row.name, row.value));
        }
    }
    if lines.is_empty() {
        return body.to_owned();
    }
    format!("{}\r\n\r\n{body}", lines.join("\r\n"))
}

/// The same dump with only its payload re-indented: the status line and the header block
/// above it stay exactly as they arrived, so `Format` on the `Raw` tab rewrites the mirror
/// of the exchange and never the bytes that were stored or shown on the `XML` tab.
pub fn format_raw_response_dump(
    status_line: &str,
    headers: &[HeaderRow],
    body: &str,
) -> Result<String, String> {
    let formatted =
        crate::common::xml_processor::format_xml(body, 4).map_err(|error| error.to_string())?;

    Ok(build_raw_response(status_line, headers, &formatted))
}
