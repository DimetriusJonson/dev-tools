//! Global variables shared by the browser client and the server.
//!
//! The stored templates are `{{ name }}`; substitution is one pass and never scans a
//! substituted value again. The page sends the plain values along with the request and
//! the server expands them together with the secure ones, so a value that itself looks
//! like a template is never expanded twice and a secure value never reaches the webview.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::restclient::rest_client_request::RestClientRequest;

/// The text a secure value shows in a saved raw-request dump.
pub const SECRET_MASK: &str = "********";
pub const MAX_NAME_CHARS: usize = 64;
/// A secure value has to fit the smallest credential store the app targets (Windows
/// Credential Manager), which counts bytes rather than characters.
pub const MAX_SECRET_BYTES: usize = 2048;
/// One namespace for every secret kept in the OS credential store. The account is the
/// variable name in lowercase, so `Token` and `token` share one entry.
pub const KEYRING_SERVICE: &str = "com.shz.app.WebDevUsefulTools.global-vars";

/// A variable as the page shows it. `value` is `None` for a secure variable: the real
/// value leaves the credential store only on an explicit reveal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalVarDto {
    pub id: String,
    pub name: String,
    pub secure: bool,
    pub value: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GlobalVarInput {
    pub name: String,
    #[serde(default)]
    pub secure: bool,
    /// `None` keeps the current value, `Some("")` clears it.
    #[serde(default)]
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VarReveal {
    pub value: String,
}

/// Names the credential store is asked about. The account is the variable name in
/// lowercase, so a rename moves the secret with the variable.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SecretRequest {
    pub name: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SecretSetRequest {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SecretRenameRequest {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SecretSupport {
    pub supported: bool,
}

/// What to do with a template whose name is not in the map: `Error` blocks a send,
/// `Keep` leaves it as it was, so a caller that expands part of a body can leave the
/// rest of the same body for a later reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Error,
    Keep,
}

pub fn is_valid_name(name: &str) -> bool {
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return false;
    }
    let mut chars = name.chars();
    let first = match chars.next() {
        Some(char) => char,
        None => return false,
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|char| char.is_ascii_alphanumeric() || char == '_')
}

/// Reads a `{{ name }}` starting at `start`: its lowercase name and the index just
/// after the closing braces. Literal braces and `%7B`/`%7D` both count, because a
/// template written in the Query table arrives percent-encoded.
fn template_at(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    let open_len = open_len_at(bytes, start)?;
    let inner_start = start + open_len;
    let mut index = inner_start;
    while index < bytes.len() {
        if let Some(close_len) = close_len_at(bytes, index) {
            let inner = std::str::from_utf8(&bytes[inner_start..index]).ok()?;
            let name = inner.trim();
            if is_valid_name(name) {
                return Some((name.to_ascii_lowercase(), index + close_len));
            }
            return None;
        }
        index += 1;
    }
    None
}

fn open_len_at(bytes: &[u8], index: usize) -> Option<usize> {
    if index + 1 < bytes.len() && bytes[index] == b'{' && bytes[index + 1] == b'{' {
        return Some(2);
    }
    if index + 5 < bytes.len()
        && bytes[index] == b'%'
        && bytes[index + 1] == b'7'
        && bytes[index + 2].eq_ignore_ascii_case(&b'b')
        && bytes[index + 3] == b'%'
        && bytes[index + 4] == b'7'
        && bytes[index + 5].eq_ignore_ascii_case(&b'b')
    {
        return Some(6);
    }
    None
}

fn close_len_at(bytes: &[u8], index: usize) -> Option<usize> {
    if index + 1 < bytes.len() && bytes[index] == b'}' && bytes[index + 1] == b'}' {
        return Some(2);
    }
    if index + 5 < bytes.len()
        && bytes[index] == b'%'
        && bytes[index + 1] == b'7'
        && bytes[index + 2].eq_ignore_ascii_case(&b'd')
        && bytes[index + 3] == b'%'
        && bytes[index + 4] == b'7'
        && bytes[index + 5].eq_ignore_ascii_case(&b'd')
    {
        return Some(6);
    }
    None
}

/// Every distinct name referenced by `text`, in the order it appears.
pub fn template_names(text: &str) -> Vec<String> {
    // An encoded template has no literal brace, so `%` counts as well.
    if !text.contains('{') && !text.contains('%') {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut names: Vec<String> = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if let Some((name, next)) = template_at(bytes, index) {
            if !names.contains(&name) {
                names.push(name);
            }
            index = next;
        } else {
            index += 1;
        }
    }
    names
}

pub fn has_template(text: &str) -> bool {
    !template_names(text).is_empty()
}

pub fn first_template_name(text: &str) -> Option<String> {
    template_names(text).first().cloned()
}

/// One pass over `text`: values are never scanned again, so a value containing
/// `{{other}}` stays literal.
pub fn substitute(text: &str, values: &HashMap<String, String>) -> Result<String, String> {
    substitute_mode(text, values, Missing::Error)
}

pub fn substitute_partial(text: &str, values: &HashMap<String, String>) -> Result<String, String> {
    substitute_mode(text, values, Missing::Keep)
}

pub fn substitute_mode(
    text: &str,
    values: &HashMap<String, String>,
    missing: Missing,
) -> Result<String, String> {
    Ok(String::from_utf8(substitute_bytes(text.as_bytes(), values, missing, false)?)
        .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
}

fn substitute_bytes(
    bytes: &[u8],
    values: &HashMap<String, String>,
    missing: Missing,
    reject_newlines: bool,
) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if let Some((name, next)) = template_at(bytes, index) {
            match values.get(&name) {
                Some(value) => {
                    if reject_newlines && (value.contains('\r') || value.contains('\n')) {
                        return Err("invalid-value:multipart=crlf".to_string());
                    }
                    out.extend_from_slice(value.as_bytes());
                    index = next;
                }
                None => match missing {
                    Missing::Error => return Err(format!("unknown-var:{name}")),
                    Missing::Keep => {
                        out.extend_from_slice(&bytes[index..next]);
                        index = next;
                    }
                },
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Ok(out)
}

/// Substitutes inside the query values only. Host, path and parameter names are not
/// template positions, so a template there is reported instead of being sent literally.
/// The URL is rebuilt only when a value actually changed.
pub fn substitute_url(url: &Url, values: &HashMap<String, String>) -> Result<Url, String> {
    substitute_url_mode(url, values, Missing::Error)
}

pub fn substitute_url_partial(url: &Url, values: &HashMap<String, String>) -> Result<Url, String> {
    substitute_url_mode(url, values, Missing::Keep)
}

fn substitute_url_mode(
    url: &Url,
    values: &HashMap<String, String>,
    missing: Missing,
) -> Result<Url, String> {
    if let Some(name) = first_template_name(url.host_str().unwrap_or_default()) {
        return Err(format!("unresolved-template:{name}"));
    }
    if let Some(name) = first_template_name(&decoded_braces(url.path())) {
        return Err(format!("unresolved-template:{name}"));
    }
    if let Some(name) = first_template_name(&decoded_braces(url.username())) {
        return Err(format!("unresolved-template:{name}"));
    }
    if let Some(password) = url.password()
        && let Some(name) = first_template_name(&decoded_braces(password))
    {
        return Err(format!("unresolved-template:{name}"));
    }
    let Some(raw_query) = url.query() else {
        return Ok(url.clone());
    };

    let segments: Vec<&str> = raw_query.split('&').collect();
    let mut rebuilt: Vec<String> = Vec::with_capacity(segments.len());
    let mut changed = false;
    for segment in segments {
        let (raw_name, raw_value) = match segment.split_once('=') {
            Some((name, value)) => (name, value),
            None => (segment, ""),
        };
        if let Some(name) = first_template_name(&form_decode(raw_name)) {
            return Err(format!("unresolved-template:{name}"));
        }
        let value = form_decode(raw_value);
        let replaced = substitute_mode(&value, values, missing)?;
        if replaced == value {
            rebuilt.push(segment.to_string());
            continue;
        }
        changed = true;
        rebuilt.push(format!("{raw_name}={}", form_encode(&replaced)));
    }

    if !changed {
        return Ok(url.clone());
    }
    let mut result = url.clone();
    result.set_query(Some(&rebuilt.join("&")));
    Ok(result)
}

/// Form encoding of a substituted value, the same rules a form body applies:
/// alphanumerics and `*`, `-`, `.`, `_` stay, a space becomes `+`, everything else is
/// percent-escaped with uppercase hex.
pub fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                encoded.push(byte as char);
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// `+` is a space and a complete `%XX` escape becomes its byte, so a template typed
/// into the Query table arrives in the form the scanner reads.
pub fn form_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                match hex {
                    Some(byte) => {
                        decoded.push(byte);
                        index += 3;
                    }
                    None => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// `Url::parse()` keeps `{` and `}` percent-encoded, so a template typed in the path
/// reaches any scanner as `%7B%7Bname%7D%7D`. Only the braces are decoded here.
pub fn decoded_braces(text: &str) -> String {
    text.replace("%7B", "{").replace("%7b", "{").replace("%7D", "}").replace("%7d", "}")
}

fn content_type_is_form(request: &RestClientRequest) -> bool {
    request.headers().iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("content-type")
            && value.to_ascii_lowercase().contains("application/x-www-form-urlencoded")
    })
}

fn content_type_is_multipart(request: &RestClientRequest) -> bool {
    request.headers().iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("content-type")
            && value.to_ascii_lowercase().contains("multipart/")
    })
}

/// The boundary of a `multipart/form-data` body, taken from its content type.
fn multipart_boundary(request: &RestClientRequest) -> Option<String> {
    let content_type = request
        .headers()
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.clone())?;
    let lower = content_type.to_ascii_lowercase();
    let start = lower.find("boundary=")? + "boundary=".len();
    let rest = content_type[start..].trim_start();
    let rest = rest.trim_start_matches('"');
    let end = rest.find(['"', ';', ' ', '\t']).unwrap_or(rest.len());
    if end == 0 { None } else { Some(rest[..end].to_owned()) }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|window| window == needle)
}

/// The byte ranges of the parts of a multipart body, one per delimiter. The first range
/// is the preamble, so a body that starts with a delimiter yields an empty first range.
/// A delimiter only counts when the boundary is followed by a line break or the closing
/// `--`, so a file that happens to contain `--boundary-text` is not split there.
fn multipart_ranges(body: &[u8], boundary: &str) -> Option<Vec<(usize, usize)>> {
    let first = format!("--{boundary}");
    let next = format!("\r\n--{boundary}");
    let mut marks: Vec<(usize, usize)> = Vec::new();
    let is_delimiter = |after: usize| {
        body.get(after..after + 2).is_some_and(|tail| tail == b"\r\n" || tail == b"--")
    };
    if body.starts_with(first.as_bytes()) && is_delimiter(first.len()) {
        marks.push((0, first.len()));
    }
    let mut search = 0;
    while let Some(found) = find_bytes(&body[search..], next.as_bytes()) {
        let pos = search + found;
        if !is_delimiter(pos + next.len()) {
            search = pos + next.len();
            continue;
        }
        marks.push((pos, next.len()));
        search = pos + next.len();
    }
    if marks.is_empty() {
        return None;
    }

    let mut ranges: Vec<(usize, usize)> = Vec::with_capacity(marks.len() + 1);
    let mut start = 0;
    for (pos, len) in marks {
        ranges.push((start, pos));
        start = pos + len;
    }
    ranges.push((start, body.len()));
    Some(ranges)
}

/// The value span of a part that is a form field. A file part is `None`: its bytes are
/// never scanned or replaced, so a document that happens to contain `{{ name }}` is
/// uploaded as it is.
fn field_value_span(body: &[u8], range: (usize, usize)) -> Option<(usize, usize)> {
    let (start, end) = range;
    let mut offset = start;
    if body[offset..end].starts_with(b"\r\n") {
        offset += 2;
    }
    // The closing delimiter leaves nothing but its dashes behind.
    if offset >= end || body[offset..end].starts_with(b"--") {
        return None;
    }

    let headers_end = offset + find_bytes(&body[offset..end], b"\r\n\r\n")?;
    let headers = String::from_utf8_lossy(&body[offset..headers_end]).to_ascii_lowercase();
    if headers.contains("filename=") {
        return None;
    }
    Some((headers_end + 4, end))
}

fn multipart_field_spans(body: &[u8], boundary: &str) -> Option<Vec<(usize, usize)>> {
    let ranges = multipart_ranges(body, boundary)?;
    Some(ranges.iter().skip(1).filter_map(|range| field_value_span(body, *range)).collect())
}

/// Substitutes only inside the form fields of a multipart body; file parts and the
/// framing go back byte for byte.
fn substitute_multipart(
    body: &[u8],
    values: &HashMap<String, String>,
    missing: Missing,
    boundary: Option<&str>,
) -> Result<Vec<u8>, String> {
    // A body whose boundary cannot be found is treated as one opaque blob; an unknown
    // template is still refused rather than sent literally.
    let spans = boundary.and_then(|boundary| multipart_field_spans(body, boundary));
    let Some(spans) = spans else {
        return substitute_bytes(body, values, missing, true);
    };

    let mut out: Vec<u8> = Vec::with_capacity(body.len());
    let mut cursor = 0;
    for (start, end) in spans {
        out.extend_from_slice(&body[cursor..start]);
        out.extend_from_slice(&substitute_bytes(&body[start..end], values, missing, true)?);
        cursor = end;
    }
    out.extend_from_slice(&body[cursor..]);
    Ok(out)
}

/// The values the page supplies: every plain variable, keyed by lowercase name. A
/// secure name is never in here, so its value stays inside the credential store.
pub fn request_var_values(request: &RestClientRequest) -> HashMap<String, String> {
    request.vars().clone()
}

/// Names of the variables a request mentions, wherever they may legally appear.
/// Positions that are never templates (host, path, header names) are left out; the
/// expansion reports them as `unresolved-template`.
pub fn request_template_names(request: &RestClientRequest) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut push = |text: &str| {
        for name in template_names(text) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    };

    if let Ok(url) = Url::parse(request.url())
        && let Some(query) = url.query()
    {
        for segment in query.split('&') {
            let (_, raw_value) = match segment.split_once('=') {
                Some((name, value)) => (name, value),
                None => (segment, ""),
            };
            push(&form_decode(raw_value));
        }
    }

    for (_, value) in request.headers() {
        push(value);
    }

    if let Ok(bytes) = request.body_bytes() {
        if content_type_is_multipart(request) {
            // Only field values are template positions. A file part is uploaded as it
            // is, so a template inside an uploaded document must not be counted.
            let boundary = multipart_boundary(request);
            let spans = boundary.and_then(|boundary| multipart_field_spans(&bytes, &boundary));
            match spans {
                Some(spans) => {
                    for (start, end) in spans {
                        push(&String::from_utf8_lossy(&bytes[start..end]));
                    }
                }
                None => push(&String::from_utf8_lossy(&bytes)),
            }
        } else {
            let text = String::from_utf8_lossy(&bytes);
            push(&text);
            push(&decoded_braces(&text));
        }
    }

    names
}

/// True when a request mentions a template anywhere, including the positions that are
/// never expanded (host, path, header name). A request with none is passed through
/// untouched, so its body is never re-encoded.
pub fn request_has_template(request: &RestClientRequest) -> bool {
    if !request_template_names(request).is_empty() {
        return true;
    }
    if let Ok(url) = Url::parse(request.url()) {
        if has_template(&decoded_braces(url.host_str().unwrap_or_default()))
            || has_template(&decoded_braces(url.path()))
        {
            return true;
        }
        if let Some(query) = url.query() {
            for segment in query.split('&') {
                let name = segment.split_once('=').map(|(name, _)| name).unwrap_or(segment);
                if has_template(&form_decode(name)) {
                    return true;
                }
            }
        }
        if let Some((user, password)) = url.password().map(|p| (url.username().to_owned(), p))
            && (has_template(&user) || has_template(password))
        {
            return true;
        }
    }
    if request.headers().iter().any(|(name, _)| has_template(name)) {
        return true;
    }
    false
}

/// Expands every template whose name is in `values`. Unknown names obey `missing`:
/// the client keeps them for the desktop server, the server rejects them.
pub fn expand_request(
    request: &RestClientRequest,
    values: &HashMap<String, String>,
    missing: Missing,
) -> Result<RestClientRequest, String> {
    let url = Url::parse(request.url()).map_err(|error| error.to_string())?;
    let new_url = substitute_url_mode(&url, values, missing)?;

    let mut headers = Vec::with_capacity(request.headers().len());
    for (name, value) in request.headers() {
        if let Some(inner) = first_template_name(name) {
            return Err(format!("unresolved-template:{inner}"));
        }
        headers.push((name.clone(), substitute_mode(value, values, missing)?));
    }

    let body_bytes = request.body_bytes().map_err(|error| error.to_string())?;
    let form = content_type_is_form(request);
    let multipart = content_type_is_multipart(request);

    // A form body is already encoded, so the scanner meets escaped braces and the
    // replacement is encoded again to keep the body valid. A multipart body is raw
    // bytes: only form fields are expanded, so a file part that happens to contain
    // `{{ name }}` is uploaded untouched, and a CR/LF in a substituted field would
    // inject a new part, so it is refused.
    let expanded = if form {
        encode_form_templates(&body_bytes, values, missing)?
    } else if multipart {
        substitute_multipart(&body_bytes, values, missing, multipart_boundary(request).as_deref())?
    } else {
        substitute_bytes(&body_bytes, values, missing, false)?
    };

    // A substituted body has a different length, so a hand-typed `Content-Length`
    // would describe the template text rather than the bytes that go on the wire.
    let body_changed = expanded != body_bytes;
    let headers = if body_changed {
        headers
            .into_iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case("content-length"))
            .collect()
    } else {
        headers
    };

    // The values are consumed here; a DTO that carries them further would put plain
    // variables into every saved copy of the request.
    let mut out = request
        .clone()
        .with_vars(HashMap::new())
        .with_url(new_url.to_string())
        .with_headers(headers);
    if form {
        // The body stays text even when the request arrived base64-flagged, so the flag
        // is cleared along with the bytes it described.
        return Ok(out
            .with_body_base64(false)
            .with_body(String::from_utf8(expanded).map_err(|error| error.to_string())?));
    }
    let expanded_text = String::from_utf8_lossy(&expanded).into_owned();
    if *request.body_base64() || multipart {
        out = out.with_binary_body(&expanded);
    } else {
        out = out.with_body(expanded_text);
    }
    Ok(out)
}

/// Form bodies are encoded, so the value has to be encoded again; the scanner already
/// accepts the escaped braces.
fn encode_form_templates(
    bytes: &[u8],
    values: &HashMap<String, String>,
    missing: Missing,
) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if let Some((name, next)) = template_at(bytes, index) {
            match values.get(&name) {
                Some(value) => {
                    out.extend_from_slice(form_encode(value).as_bytes());
                    index = next;
                }
                None => match missing {
                    Missing::Error => return Err(format!("unknown-var:{name}")),
                    Missing::Keep => {
                        out.extend_from_slice(&bytes[index..next]);
                        index = next;
                    }
                },
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Ok(out)
}

/// Replaces every used secret in a raw dump with `SECRET_MASK`, both as typed and as
/// the form encoding a query or form body applies. The `Content-Length` line is left
/// alone: it describes the real body, and a short secret could otherwise swallow a
/// digit of it.
pub fn mask_dump(dump: &str, secrets: &[String]) -> String {
    // Masking the whole text keeps a secret that spans lines (a JSON body, say) intact;
    // only then are the `Content-Length` lines put back, because they describe the bytes
    // that really go on the wire and are not a place a secret can be.
    let mut masked = dump.to_string();
    for secret in secrets {
        if secret.is_empty() {
            continue;
        }
        masked = masked.replace(secret.as_str(), SECRET_MASK);
        let encoded = form_encode(secret);
        if encoded != *secret {
            masked = masked.replace(&encoded, SECRET_MASK);
        }
    }

    let mut out = String::with_capacity(masked.len());
    let original = dump.split_inclusive('\n');
    let masked_lines: Vec<&str> = masked.split_inclusive('\n').collect();
    let original_lines: Vec<&str> = original.collect();
    // A secret that spans a line break shifts every later line, so the two dumps no
    // longer line up; masking wins, because a wrong digit is harmless and a secret is not.
    let aligned = original_lines.len() == masked_lines.len();
    for (index, masked_line) in masked_lines.into_iter().enumerate() {
        let is_length =
            index > 0 && masked_line.to_ascii_lowercase().starts_with("content-length:");
        if is_length && aligned {
            out.push_str(original_lines[index]);
        } else {
            out.push_str(masked_line);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_basics() {
        assert_eq!(template_names("a {{ x }} b {{y}}"), vec!["x", "y"]);
        assert_eq!(template_names("{{ not a name }}"), Vec::<String>::new());
        assert_eq!(template_names("%7B%7Bname%7D%7D"), vec!["name"]);
        let map = HashMap::from([("x".to_string(), "1".to_string())]);
        assert_eq!(substitute("a {{x}}", &map).unwrap(), "a 1");
        assert_eq!(substitute("{{x}}", &map).unwrap(), "1");
        assert_eq!(substitute_partial("{{y}}", &map).unwrap(), "{{y}}");
        assert!(substitute("{{y}}", &map).is_err());
    }

    #[test]
    fn url_only_query_values() {
        let map = HashMap::from([("x".to_string(), "a b".to_string())]);
        let url = Url::parse("http://h/p?q={{x}}&k=v").unwrap();
        let out = substitute_url(&url, &map).unwrap();
        assert_eq!(out.as_str(), "http://h/p?q=a+b&k=v");

        let bad = Url::parse("http://h/{{x}}?q=1").unwrap();
        assert!(substitute_url(&bad, &map).unwrap_err().starts_with("unresolved-template:"));
    }

    fn multipart(body: &[u8]) -> RestClientRequest {
        RestClientRequest::default()
            .with_method("POST".to_owned())
            .with_url("http://h/up".to_owned())
            .with_headers(vec![(
                "Content-Type".to_owned(),
                "multipart/form-data; boundary=BoUnDaRy".to_owned(),
            )])
            .with_binary_body(body)
    }

    const BODY: &str = "--BoUnDaRy\r\ncontent-disposition: form-data; name=\"field\"\r\n\r\n{{ token }}\r\n--BoUnDaRy\r\ncontent-disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\ncontent-type: text/plain\r\n\r\n{{ token }}\r\n--BoUnDaRy--\r\n";

    #[test]
    fn multipart_skips_file_parts() {
        let request = multipart(BODY.as_bytes());
        assert_eq!(request_template_names(&request), vec!["token"]);

        let map = HashMap::from([("token".to_string(), "secret".to_string())]);
        let out = expand_request(&request, &map, Missing::Error).unwrap();
        let bytes = out.body_bytes().unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("name=\"field\"\r\n\r\nsecret\r\n"));
        assert!(
            text.contains("filename=\"a.txt\"\r\ncontent-type: text/plain\r\n\r\n{{ token }}\r\n")
        );
    }

    #[test]
    fn multipart_keeps_a_file_that_contains_the_boundary_text() {
        let body = "--BoUnDaRy\r\ncontent-disposition: form-data; name=\"field\"\r\n\r\n{{ a }}\r\n--BoUnDaRy\r\ncontent-disposition: form-data; name=\"file\"; filename=\"a.txt\"\r\n\r\nline\r\n--BoUnDaRy-text\r\n{{ b }}\r\n--BoUnDaRy--\r\n";
        let request = multipart(body.as_bytes());
        assert_eq!(request_template_names(&request), vec!["a"]);
    }

    #[test]
    fn multipart_rejects_newline_in_field() {
        let request = multipart(BODY.as_bytes());
        let map = HashMap::from([("token".to_string(), "a\r\nb".to_string())]);
        let error = expand_request(&request, &map, Missing::Error).unwrap_err();
        assert_eq!(error, "invalid-value:multipart=crlf");
    }

    #[test]
    fn form_body_is_encoded() {
        let request = RestClientRequest::default()
            .with_method("POST".to_owned())
            .with_url("http://h/".to_owned())
            .with_headers(vec![(
                "Content-Type".to_owned(),
                "application/x-www-form-urlencoded".to_owned(),
            )])
            .with_body("a=%7B%7Bx%7D%7D".to_owned());
        let map = HashMap::from([("x".to_string(), "a b".to_string())]);
        let out = expand_request(&request, &map, Missing::Error).unwrap();
        assert_eq!(out.body(), "a=a+b");
        assert!(!out.body_base64());
    }

    #[test]
    fn dump_masks_secrets_but_not_content_length() {
        let dump = "POST / HTTP/1.1\r\ncontent-length: 7\r\n\r\ns3cr3t";
        let masked = mask_dump(dump, &["s3cr3t".to_string()]);
        assert_eq!(masked, "POST / HTTP/1.1\r\ncontent-length: 7\r\n\r\n********");
    }

    #[test]
    fn dump_masks_a_secret_that_spans_lines() {
        let dump = "POST / HTTP/1.1\r\ncontent-length: 15\r\n\r\n{\"t\":\"a\nb\"}";
        let masked = mask_dump(dump, &["a\nb".to_string()]);
        assert!(!masked.contains("a\nb"));
        assert!(masked.contains(SECRET_MASK));
    }

    #[test]
    fn dump_masks_short_secrets_inside_numbers() {
        let dump = "POST / HTTP/1.1\r\ncontent-length: 37\r\n\r\n3";
        let masked = mask_dump(dump, &["3".to_string()]);
        assert!(masked.contains("content-length: 37"));
        assert!(masked.ends_with(SECRET_MASK));
    }

    #[test]
    fn vars_are_dropped_from_output() {
        let request = RestClientRequest::default()
            .with_method("GET".to_owned())
            .with_url("http://h/?q={{x}}".to_owned())
            .with_vars(HashMap::from([("x".to_string(), "1".to_string())]));
        let map = request_var_values(&request);
        let out = expand_request(&request, &map, Missing::Error).unwrap();
        assert!(out.vars().is_empty());
    }
}
