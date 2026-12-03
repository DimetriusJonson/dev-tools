//! cURL command parser ported from the Svelte reference (`utils/curl/parse.ts`).

use base64::{Engine, engine::general_purpose::STANDARD};
use quick_xml::Reader;

use crate::common::curl_parser::{
    parsed_request::{CurlBodyType, CurlFileRow, ParsedRequest},
    tokenize::tokenize_curl,
};

const FLAGS_WITH_VALUE: &[&str] = &[
    "-o",
    "--output",
    "-m",
    "--max-time",
    "--connect-timeout",
    "-x",
    "--proxy",
    "--cacert",
    "--cert",
    "--key",
    "--retry",
    "--retry-delay",
    "--resolve",
    "--interface",
    "--limit-rate",
];

const FLAGS_IGNORED: &[&str] = &[
    "-L",
    "--location",
    "-k",
    "--insecure",
    "-s",
    "--silent",
    "-S",
    "--show-error",
    "-v",
    "--verbose",
    "-i",
    "--include",
    "-f",
    "--fail",
    "--compressed",
    "--http1.1",
    "--http2",
    "--http2-prior-knowledge",
    "-g",
    "--globoff",
];

/// Parses a cURL command the way a POSIX shell, bash ANSI-C quoting or the cmd.exe
/// export of a browser would. `None` means the clipboard does not hold a usable cURL
/// command: another executable, no URL, or an empty input.
pub fn parse_curl_cmd(command: &str) -> Option<ParsedRequest> {
    // A caret-quoted command keeps its own line breaks: inside a quoted argument cmd
    // escapes a break as `^` + break, and dropping the caret alone preserves the body.
    // Every other flavor folds a line continuation into a space instead.
    let caret_quoted = uses_cmd_caret_quoting(command);
    let mut normalized = command.replace("\\\r\n", " ").replace("\\\n", " ");
    if !caret_quoted {
        normalized = normalized.replace("^\r\n", " ").replace("^\n", " ");
    }
    // Windows commands quote arguments either plainly (`"value"`) or with a caret
    // (`^"value^"`), and batch files double `%`. A caret before a quote covers the
    // browser's cmd.exe flavor, whose arguments are fully caret-escaped; a plain
    // `curl.exe` command only loses its quoting carets, so literal carets in values
    // survive. POSIX commands never enter either branch.
    let first_word = normalized.trim_start().split_whitespace().next().unwrap_or("");
    if caret_quoted {
        normalized = unescape_cmd_text(&normalized);
    } else if first_word.to_lowercase().ends_with("curl.exe") {
        normalized = normalized.replace("^\"", "\"").replace("%%", "%");
    }

    let tokens = tokenize_curl(&normalized);
    let executable = tokens.first().map(|token| basename_of(token).to_lowercase())?;
    if executable != "curl" && executable != "curl.exe" {
        return None;
    }

    let mut method = String::new();
    let mut url = String::new();
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut body_parts: Vec<String> = Vec::new();
    let mut multipart: Vec<(String, String)> = Vec::new();
    let mut files: Vec<CurlFileRow> = Vec::new();

    let mut index = 1;
    while index < tokens.len() {
        let token = tokens[index].as_str();

        if token == "-X" || token == "--request" {
            if let Some(value) = tokens.get(index + 1) {
                method = value.clone();
            }
            index += 1;
        } else if token == "-H" || token == "--header" {
            add_header(&mut headers, tokens.get(index + 1).map(String::as_str).unwrap_or(""));
            index += 1;
        } else if token == "-F" || token == "--form" {
            add_form_part(
                tokens.get(index + 1).map(String::as_str).unwrap_or(""),
                true,
                &mut multipart,
                &mut files,
            );
            index += 1;
        } else if token == "--form-string" {
            add_form_part(
                tokens.get(index + 1).map(String::as_str).unwrap_or(""),
                false,
                &mut multipart,
                &mut files,
            );
            index += 1;
        } else if matches!(token, "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii")
        {
            body_parts.push(tokens.get(index + 1).cloned().unwrap_or_default());
            index += 1;
        } else if token == "--data-urlencode" {
            let value = tokens.get(index + 1).cloned().unwrap_or_default();
            if let Some(separator) = value.find('=')
                && separator > 0
            {
                let name = encode_uri_component(&value[..separator]);
                let raw = encode_uri_component(&value[separator + 1..]);
                body_parts.push(format!("{}={}", name, raw));
            } else {
                body_parts.push(encode_uri_component(&value));
            }
            index += 1;
        } else if token == "--url" {
            if let Some(value) = tokens.get(index + 1) {
                url = value.clone();
            }
            index += 1;
        } else if token == "-b" || token == "--cookie" {
            let value = tokens.get(index + 1).map(String::as_str).unwrap_or("");
            if value.contains('=') {
                add_header(&mut headers, &format!("Cookie: {}", value));
            }
            index += 1;
        } else if token == "-A" || token == "--user-agent" {
            add_header(
                &mut headers,
                &format!("User-Agent: {}", tokens.get(index + 1).map(String::as_str).unwrap_or("")),
            );
            index += 1;
        } else if token == "-e" || token == "--referer" {
            add_header(
                &mut headers,
                &format!("Referer: {}", tokens.get(index + 1).map(String::as_str).unwrap_or("")),
            );
            index += 1;
        } else if token == "-u" || token == "--user" {
            let credentials = tokens.get(index + 1).map(String::as_str).unwrap_or("");
            if !credentials.is_empty() {
                add_header(
                    &mut headers,
                    &format!("Authorization: Basic {}", STANDARD.encode(credentials.as_bytes())),
                );
            }
            index += 1;
        } else if FLAGS_WITH_VALUE.contains(&token) {
            index += 1;
        } else if FLAGS_IGNORED.contains(&token) {
            // Ignored on purpose: these flags do not shape the imported request.
        } else if token.starts_with('-') {
            // An unknown flag is dropped together with nothing: curl's own default for
            // it is what a re-run would do anyway.
        } else if url.is_empty() {
            url = token.to_owned();
        }

        index += 1;
    }

    if url.trim().is_empty() {
        return None;
    }

    let raw_body = body_parts.join("&");
    // A browser export puts the whole multipart body into `--data-raw`, so the payload
    // itself is the source of the `Form` tables, not only `-F` flags.
    let mut embedded = if raw_body.is_empty() {
        None
    } else {
        parse_multipart_body(get_header(&headers, "content-type"), &raw_body)
    };
    if embedded.is_none()
        && caret_quoted
        && let Some(wrapped) = cmd_wrapped_payload(command)
    {
        embedded = parse_multipart_body(get_header(&headers, "content-type"), &wrapped);
    }
    let embedded_found = embedded.is_some();
    if let Some((fields, file_rows)) = embedded {
        multipart.extend(fields);
        files.extend(file_rows);
    }

    let has_form_parts = !multipart.is_empty() || !files.is_empty();
    // curl sends `-d` together with `-F` as extra parts of the same multipart body.
    if has_form_parts && !raw_body.is_empty() && !embedded_found {
        multipart.extend(parse_form(&raw_body));
    }
    // The client generates the boundary, so an imported boundary from another tool is
    // noise the user cannot act on; dropping it keeps the header list honest.
    if has_form_parts
        && let Some(index) =
            headers.iter().position(|(name, _)| name.eq_ignore_ascii_case("content-type"))
    {
        headers.remove(index);
    }

    let content_type = get_header(&headers, "content-type");
    let imported_type = if has_form_parts {
        CurlBodyType::Multipart
    } else {
        body_type_from_content_type(content_type).unwrap_or_else(|| sniff_body_type(&raw_body))
    };
    let text_body = unescape_imported_body(&raw_body, imported_type);
    // Re-sniff after de-escaping: an escaped payload usually only looks like JSON or
    // XML once the escapes are gone, and there is no Content-Type to trust.
    let body_type = if has_form_parts {
        CurlBodyType::Multipart
    } else {
        body_type_from_content_type(content_type).unwrap_or_else(|| sniff_body_type(&text_body))
    };
    let form = if body_type == CurlBodyType::Form { parse_form(&raw_body) } else { Vec::new() };
    // Form-encode rows and Form tables live in their own storage, so an imported body
    // of those kinds does not occupy the JSON/XML/Text buffer.
    let body = if matches!(body_type, CurlBodyType::Form | CurlBodyType::Multipart) {
        String::new()
    } else {
        text_body
    };

    let method = if method.is_empty() {
        if !raw_body.is_empty() || has_form_parts { "POST" } else { "GET" }
    } else {
        method.as_str()
    };

    Some(ParsedRequest {
        method: method.to_uppercase(),
        url,
        headers,
        body,
        body_type,
        form,
        multipart,
        files,
    })
}

fn split_header(value: &str) -> Option<(String, String)> {
    let separator = value.find(':')?;
    let name = value[..separator].trim();
    if name.is_empty() {
        return None;
    }
    Some((name.to_owned(), value[separator + 1..].trim().to_owned()))
}

fn add_header(headers: &mut Vec<(String, String)>, value: &str) {
    let Some((name, header_value)) = split_header(value) else {
        return;
    };
    if let Some(existing) = headers.iter_mut().find(|(key, _)| key.eq_ignore_ascii_case(&name)) {
        *existing = (name, header_value);
    } else {
        headers.push((name, header_value));
    }
}

fn get_header<'a>(headers: &'a [(String, String)], name: &str) -> &'a str {
    headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
        .unwrap_or("")
}

/// `-F name=@file` uploads a file; `--form-string` keeps `@` as literal text.
fn add_form_part(
    raw: &str,
    interpret_file: bool,
    multipart: &mut Vec<(String, String)>,
    files: &mut Vec<CurlFileRow>,
) {
    let Some(separator) = raw.find('=') else {
        return;
    };
    let name = &raw[..separator];
    if name.is_empty() {
        return;
    }
    let (value, filename) = split_form_parameters(&raw[separator + 1..]);
    if interpret_file && value.starts_with('@') && value.len() > 1 {
        let path = value[1..].to_owned();
        let filename = if filename.is_empty() { basename_of(&path) } else { filename };
        files.push(CurlFileRow { name: name.to_owned(), path, filename });
    } else {
        multipart.push((name.to_owned(), value));
    }
}

/// curl's `-F` grammar puts trailing parameters after the value
/// (`name=@file.txt;filename=alias.txt;type=text/plain`). Only `filename` and `type`
/// are taken apart, so a semicolon inside the value itself survives.
fn split_form_parameters(raw: &str) -> (String, String) {
    let bytes = raw.as_bytes();
    let mut value = String::new();
    let mut filename = String::new();
    let mut pending = 0;
    let mut scan = 0;

    while scan < bytes.len() {
        if bytes[scan] == b';' {
            let tail = &raw[scan..];
            let matched = if tail.starts_with(";filename=") {
                Some((";filename=", true))
            } else if tail.starts_with(";type=") {
                Some((";type=", false))
            } else {
                None
            };
            if let Some((pattern, is_filename)) = matched {
                value.push_str(&raw[pending..scan]);
                let start = scan + pattern.len();
                let mut end = start;
                while end < bytes.len() && bytes[end] != b';' {
                    end += 1;
                }
                if is_filename {
                    filename = raw[start..end].to_owned();
                }
                pending = end;
                scan = end;
                continue;
            }
        }
        scan += 1;
    }

    value.push_str(&raw[pending..]);
    (value, filename)
}

/// cmd.exe escapes every special character with a caret, so Chrome's "Copy as cURL
/// (cmd)" wraps each argument in `^"…^"`. A caret before a double quote is the marker,
/// and it is only looked for outside POSIX single-quoted arguments.
fn uses_cmd_caret_quoting(command: &str) -> bool {
    let chars: Vec<char> = command.chars().collect();
    let mut in_single_quote = false;
    for (index, character) in chars.iter().enumerate() {
        if in_single_quote {
            if *character == '\'' {
                in_single_quote = false;
            }
            continue;
        }
        if *character == '\'' {
            in_single_quote = true;
            continue;
        }
        if *character == '^' && chars.get(index + 1) == Some(&'"') {
            return true;
        }
    }
    false
}

/// Strips cmd.exe's caret escaping and the doubled `%` of a batch file.
fn unescape_cmd_text(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut result = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '^' && index + 1 < chars.len() {
            result.push(chars[index + 1]);
            index += 2;
        } else {
            result.push(chars[index]);
            index += 1;
        }
    }
    result.replace("%%", "%")
}

/// Boundary of a `multipart/form-data; boundary=…` value, without its quotes.
fn content_type_boundary(content_type: &str) -> String {
    let lower = content_type.to_ascii_lowercase();
    let Some(index) = lower.find("boundary=") else {
        return String::new();
    };
    let rest = &content_type[index + "boundary=".len()..];
    let end = rest.find(';').unwrap_or(rest.len());
    let value = rest[..end].trim();
    let value = value.strip_prefix('"').unwrap_or(value);
    let value = value.strip_suffix('"').unwrap_or(value);
    value.to_owned()
}

/// `name="…"` or `name=…` of a part header line; `filename` cannot match `name`.
///
/// The quoted form wins, and its text runs to the next quote, exactly like the regular
/// expression of the reference parser.
fn part_attribute(header_text: &str, attribute: &str) -> String {
    if let Some(value) = quoted_attribute(header_text, attribute) {
        return value;
    }
    unquoted_attribute(header_text, attribute).unwrap_or_default()
}

/// Index just past `attribute=` when the attribute name stands on its own there.
fn attribute_value_start(header_text: &str, attribute: &str, quoted: bool) -> Option<usize> {
    let lower_header = header_text.to_ascii_lowercase();
    let lower_attribute = attribute.to_ascii_lowercase();
    let suffix = if quoted { "=\"" } else { "=" };

    let mut from = 0;
    while let Some(found) = lower_header[from..].find(&lower_attribute) {
        let index = from + found;
        from = index + 1;
        // A word boundary: the attribute name must not be the tail of a longer one.
        let byte_before = index.checked_sub(1).map(|before| lower_header.as_bytes()[before]);
        let boundary =
            byte_before.is_none_or(|byte| !(byte.is_ascii_alphanumeric() || byte == b'_'));
        if !boundary {
            continue;
        }
        let after = index + lower_attribute.len();
        if header_text[after..].starts_with(suffix) {
            return Some(after + suffix.len());
        }
    }
    None
}

fn quoted_attribute(header_text: &str, attribute: &str) -> Option<String> {
    let start = attribute_value_start(header_text, attribute, true)?;
    let rest = &header_text[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

fn unquoted_attribute(header_text: &str, attribute: &str) -> Option<String> {
    let start = attribute_value_start(header_text, attribute, false)?;
    let rest = &header_text[start..];
    let end = rest.find([';', ' ', '\t', '\r', '\n']).unwrap_or(rest.len());
    Some(rest[..end].to_owned())
}

/// Reads a file name out of a `Content-Disposition` value: the RFC 5987 extended form
/// wins over the plain one, and an empty parameter answers `None`.
fn filename_from_disposition(value: &str) -> Option<String> {
    if value.is_empty() {
        return None;
    }

    if let Some(extended) = disposition_parameter(value, "filename*") {
        let extended = extended.trim();
        let raw = strip_utf8_prefix(extended);
        let decoded = urlencoding::decode(raw)
            .map(|decoded| decoded.into_owned())
            .unwrap_or_else(|_| raw.to_owned());
        return if decoded.is_empty() { None } else { Some(decoded) };
    }

    if let Some(plain) = disposition_parameter(value, "filename") {
        let plain = plain.trim();
        let plain = plain.strip_prefix('"').unwrap_or(plain);
        let plain = plain.strip_suffix('"').unwrap_or(plain);
        return if plain.is_empty() { None } else { Some(plain.to_owned()) };
    }

    None
}

fn strip_utf8_prefix(value: &str) -> &str {
    const PREFIX: &[u8] = b"utf-8''";
    match value.as_bytes().get(..PREFIX.len()) {
        Some(prefix) if prefix.eq_ignore_ascii_case(PREFIX) => &value[PREFIX.len()..],
        _ => value,
    }
}

fn disposition_parameter(value: &str, name: &str) -> Option<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        // Skip the separators between parameters.
        while index < chars.len() && (chars[index] == ';' || chars[index].is_whitespace()) {
            index += 1;
        }
        let key_start = index;
        while index < chars.len() && chars[index] != '=' && chars[index] != ';' {
            index += 1;
        }
        let key: String = chars[key_start..index].iter().collect();
        let key = key.trim();
        if index >= chars.len() || chars[index] == ';' {
            // A bare disposition type (`attachment`) or a parameter without a value.
            continue;
        }
        index += 1; // '='
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }

        if index < chars.len() && chars[index] == '"' {
            index += 1;
            let value_start = index;
            let mut escaped = false;
            while index < chars.len() {
                let character = chars[index];
                if escaped {
                    escaped = false;
                } else if character == '\\' {
                    escaped = true;
                } else if character == '"' {
                    break;
                }
                index += 1;
            }
            if key.eq_ignore_ascii_case(name) {
                return Some(chars[value_start..index].iter().collect());
            }
            if index < chars.len() {
                index += 1; // the closing quote
            }
        } else {
            let value_start = index;
            while index < chars.len() && chars[index] != ';' {
                index += 1;
            }
            if key.eq_ignore_ascii_case(name) {
                let value: String = chars[value_start..index].iter().collect();
                return Some(value.trim().to_owned());
            }
        }
    }
    None
}

/// Splits a `multipart/form-data` payload that an exporter put into `--data-raw` back
/// into parts. `boundary_hint` may be empty: then the boundary is read from the first
/// delimiter line. A body with no delimiter, or with no `Content-Disposition` part, is
/// not a multipart dump and answers `None` so the caller keeps it as text.
///
/// A part with `filename` cannot carry its bytes through a command line, so it becomes
/// a file row without a path; the `Form` tab then reports the missing file instead of
/// sending an empty part.
fn parse_multipart_body(
    boundary_hint: &str,
    body: &str,
) -> Option<(Vec<(String, String)>, Vec<CurlFileRow>)> {
    if body.trim().is_empty() {
        return None;
    }

    let mut boundary = content_type_boundary(boundary_hint);
    if boundary.is_empty()
        && let Some(rest) = body.strip_prefix("--")
    {
        boundary = rest.split(['\r', '\n']).next().unwrap_or("").to_owned();
    }
    if boundary.is_empty() || !body.contains(&format!("--{}", boundary)) {
        return None;
    }

    let delimiter = format!("--{}", boundary);
    let mut fields: Vec<(String, String)> = Vec::new();
    let mut files: Vec<CurlFileRow> = Vec::new();

    // Everything before the first delimiter is a preamble, and the chunk after the
    // closing `--boundary--` starts with the remaining `--`.
    for chunk in body.split(&delimiter).skip(1) {
        let text = strip_leading_framing(chunk);
        if text.is_empty() || text.starts_with("--") {
            break;
        }
        let Some(header_end) = find_blank_line(text) else {
            continue;
        };
        let header_text = &text[..header_end];
        // Only the `Content-Disposition` line carries the part's names: the parameter
        // runs to the next `;` or to the end of that line, so `Content-Type` below it
        // must not be swallowed into the file name.
        let disposition = content_disposition_line(header_text);
        if !disposition.to_ascii_lowercase().contains("form-data") {
            continue;
        }
        let name = part_attribute(&disposition, "name");
        if name.is_empty() {
            continue;
        }
        // The value is whatever sits between the blank line and the next delimiter; the
        // framing runs around it belong to the dump, not to the part.
        let value = strip_trailing_framing(strip_leading_framing(&text[header_end..]));
        match filename_from_disposition(&disposition) {
            Some(filename) => files.push(CurlFileRow { name, path: String::new(), filename }),
            None => fields.push((name, value.to_owned())),
        }
    }

    if fields.is_empty() && files.is_empty() { None } else { Some((fields, files)) }
}

fn content_disposition_line(header_text: &str) -> String {
    let lower = header_text.to_ascii_lowercase();
    let Some(index) = lower.find("content-disposition:") else {
        return String::new();
    };
    let rest = &header_text[index..];
    let end = rest.find(['\r', '\n']).unwrap_or(rest.len());
    rest[..end].to_owned()
}

/// A dumped break, together with the indentation a continuation line carries with it:
/// cmd.exe escapes a break as `^` + break and the joiner of a multi-line command adds
/// two spaces, so one payload break can reach the parser as two breaks and start the
/// next line with spaces.
fn strip_leading_framing(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut seen_break = false;
    while index < bytes.len() && (bytes[index] == b'\r' || bytes[index] == b'\n') {
        seen_break = true;
        index += 1;
        while index < bytes.len() && (bytes[index] == b' ' || bytes[index] == b'\t') {
            index += 1;
        }
    }
    if seen_break { &text[index..] } else { text }
}

fn strip_trailing_framing(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut start = bytes.len();
    let mut saw_break = false;
    // The framing is the whole trailing run of breaks and indentation; spaces alone are
    // part of the value, so the run only counts when a break is in it.
    while start > 0 {
        match bytes[start - 1] {
            b' ' | b'\t' => start -= 1,
            b'\r' | b'\n' => {
                saw_break = true;
                start -= 1;
            }
            _ => break,
        }
    }
    if saw_break { &text[..start] } else { text }
}

fn find_blank_line(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    for index in 0..bytes.len() {
        if bytes[index] != b'\r' && bytes[index] != b'\n' {
            continue;
        }
        let mut next = index + 1;
        while next < bytes.len() && (bytes[next] == b' ' || bytes[next] == b'\t') {
            next += 1;
        }
        if next < bytes.len() && (bytes[next] == b'\r' || bytes[next] == b'\n') {
            return Some(index);
        }
    }
    None
}

/// Chrome's "Copy as cURL (cmd)" writes a multipart payload *after* an empty
/// `--data-raw "^"`: the dump continues on the following lines, each closed by the `^`
/// that joins the next line and indented like the arguments. Tokenizing cannot carry it
/// — a delimiter line starts with `-`, so it reads as an unknown flag — so the dump is
/// rebuilt from the raw text instead.
fn cmd_wrapped_payload(command: &str) -> Option<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut tail: Option<Vec<char>> = None;
    let mut index = 0;

    while index < chars.len() {
        let boundary = index == 0 || chars[index - 1].is_whitespace();
        if boundary && let Some(flag_length) = data_flag_length(&chars[index..]) {
            let mut after = index + flag_length;
            let space_start = after;
            while after < chars.len() && (chars[after] == ' ' || chars[after] == '\t') {
                after += 1;
            }
            if after > space_start {
                // `\S+`: the argument of the flag, which must be a placeholder such as
                // `""`, `"^"` or `^"^"`.
                let argument_start = after;
                while after < chars.len() && !chars[after].is_whitespace() {
                    after += 1;
                }
                let placeholder: String = chars[argument_start..after].iter().collect();
                let meaningful: String = placeholder
                    .chars()
                    .filter(|character| !matches!(character, '^' | '"' | '\''))
                    .collect();
                if meaningful.is_empty() {
                    tail = Some(chars[after..].to_vec());
                }
                index = after;
                continue;
            }
        }
        index += 1;
    }

    let tail: String = tail?.iter().collect();
    if tail.trim().is_empty() {
        return None;
    }

    let unescaped = unescape_cmd_text(&tail);
    let normalized = unescaped.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = normalized
        .split('\n')
        .map(|line| line.trim_matches(|character| character == ' ' || character == '\t').to_owned())
        .collect();
    while lines.first().is_some_and(|line| line.is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }

    if lines.len() > 1 { Some(lines.join("\r\n")) } else { None }
}

fn data_flag_length(chars: &[char]) -> Option<usize> {
    const FLAGS: [&str; 5] = ["--data-raw", "--data-binary", "--data-ascii", "--data", "-d"];
    for flag in FLAGS {
        let pattern: Vec<char> = flag.chars().collect();
        if chars.len() > pattern.len()
            && chars[..pattern.len()].iter().zip(pattern.iter()).all(|(left, right)| left == right)
            && matches!(chars[pattern.len()], ' ' | '\t')
        {
            return Some(pattern.len());
        }
    }
    None
}

fn sniff_body_type(body: &str) -> CurlBodyType {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return CurlBodyType::Text;
    }
    if (trimmed.starts_with('{') || trimmed.starts_with('['))
        && serde_json::from_str::<serde_json::Value>(trimmed).is_ok()
    {
        return CurlBodyType::Json;
    }
    if trimmed.starts_with('<') {
        return CurlBodyType::Xml;
    }
    CurlBodyType::Text
}

fn body_type_from_content_type(content_type: &str) -> Option<CurlBodyType> {
    let value = content_type.to_lowercase();
    if value.contains("multipart/form-data") {
        return Some(CurlBodyType::Multipart);
    }
    if value.contains("json") {
        return Some(CurlBodyType::Json);
    }
    if value.contains("xml") {
        return Some(CurlBodyType::Xml);
    }
    if value.contains("x-www-form-urlencoded") {
        return Some(CurlBodyType::Form);
    }
    if value.starts_with("text/") || !value.is_empty() {
        return Some(CurlBodyType::Text);
    }
    None
}

/// Exporters that are not shell-correct wrap the payload in plain quotes and still
/// escape it (`\"`, `\n`), so the shell would send the backslashes literally. Only
/// these sequences mark a value as escaped; `\u` is excluded because JSON bodies use
/// it as real content.
fn has_escaped_payload(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    for index in 0..chars.len() {
        if chars[index] == '\\'
            && let Some(next) = chars.get(index + 1)
            && matches!(next, 'n' | 'r' | 't' | 'b' | 'f' | 'v' | '"' | '\'')
        {
            return true;
        }
    }
    false
}

fn decode_payload_escapes(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut result = String::with_capacity(value.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '\\' && index + 1 < chars.len() {
            let next = chars[index + 1];
            let decoded = match next {
                'n' => Some('\n'),
                'r' => Some('\r'),
                't' => Some('\t'),
                'b' => Some('\u{8}'),
                'f' => Some('\u{c}'),
                'v' => Some('\u{b}'),
                '"' => Some('"'),
                '\'' => Some('\''),
                '\\' => Some('\\'),
                _ => None,
            };
            match decoded {
                Some(character) => result.push(character),
                None => {
                    result.push('\\');
                    result.push(next);
                }
            }
            index += 2;
        } else {
            result.push(chars[index]);
            index += 1;
        }
    }
    result
}

/// `None` when the body type has no grammar to check against.
fn is_structured_body_valid(body_type: CurlBodyType, text: &str) -> Option<bool> {
    if text.trim().is_empty() {
        return None;
    }
    match body_type {
        CurlBodyType::Json => Some(serde_json::from_str::<serde_json::Value>(text).is_ok()),
        CurlBodyType::Xml => Some(xml_is_valid(text)),
        _ => None,
    }
}

fn xml_is_valid(text: &str) -> bool {
    let mut reader = Reader::from_str(text);
    loop {
        match reader.read_event() {
            Ok(quick_xml::events::Event::Eof) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
}

/// Turns shell-level escape sequences of an imported body back into characters. It
/// runs only when the raw text cannot be what the user meant: a body that already
/// parses as JSON/XML is kept verbatim, and a body with real line breaks is kept too,
/// because there `\n` is content rather than an encoded break. Form-encode bodies are
/// left alone: their rows go into a table that cannot hold control characters.
fn unescape_imported_body(raw: &str, body_type: CurlBodyType) -> String {
    if raw.is_empty() || body_type == CurlBodyType::Form || !has_escaped_payload(raw) {
        return raw.to_owned();
    }
    let decoded = decode_payload_escapes(raw);
    if decoded == raw {
        return raw.to_owned();
    }
    if is_structured_body_valid(body_type, raw) == Some(true) {
        return raw.to_owned();
    }
    if is_structured_body_valid(body_type, &decoded) == Some(true) {
        return decoded;
    }
    if raw.contains(['\r', '\n']) { raw.to_owned() } else { decoded }
}

fn parse_form(body: &str) -> Vec<(String, String)> {
    if body.trim().is_empty() {
        return Vec::new();
    }
    body.split('&')
        .filter(|segment| !segment.is_empty())
        .map(|segment| match segment.find('=') {
            Some(separator) => (
                decode_query_part(&segment[..separator]),
                decode_query_part(&segment[separator + 1..]),
            ),
            None => (decode_query_part(segment), String::new()),
        })
        .collect()
}

/// Splits a query part the way `URLSearchParams` does: `+` is a space and a complete
/// `%XX` escape becomes its character; a broken escape keeps the text as it stands.
fn decode_query_part(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len()
                && bytes[index + 1].is_ascii_hexdigit()
                && bytes[index + 2].is_ascii_hexdigit() =>
            {
                let hex = &value[index + 1..index + 3];
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => out.push(byte),
                    Err(_) => out.extend_from_slice(&bytes[index..index + 3]),
                }
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `encodeURIComponent`, which leaves these characters unescaped.
fn encode_uri_component(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for byte in value.bytes() {
        let character = byte as char;
        if character.is_ascii_alphanumeric()
            || matches!(character, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')')
        {
            result.push(character);
        } else {
            result.push_str(&format!("%{:02X}", byte));
        }
    }
    result
}

/// Last path segment of a POSIX or Windows path.
fn basename_of(path: &str) -> String {
    let trimmed = path.trim_end_matches(|character| character == '/' || character == '\\');
    match trimmed.rfind(|character| character == '/' || character == '\\') {
        Some(index) => trimmed[index + 1..].to_owned(),
        None => trimmed.to_owned(),
    }
}
