//! cURL command builder ported from the Svelte reference (`utils/curl/build.ts`).

use leptos::prelude::GetUntracked;

use crate::{
    components::layout::property_editor::KeyValueTableItem,
    domain::rest_client::model::{
        request_body_kind::RequestBodyKind, request_params::RequestParams,
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CurlShell {
    Posix,
    Windows,
}

pub struct CurlHeader {
    pub name: String,
    pub value: String,
}

pub struct CurlFormField {
    pub name: String,
    pub value: String,
}

pub struct CurlFormFile {
    pub name: String,
    pub path: String,
    pub filename: String,
}

/// Everything the command needs, already resolved: a multipart request carries its
/// parts instead of a text body, and a form-encode request carries its encoded body.
pub struct CurlRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<CurlHeader>,
    pub body: String,
    pub multipart: Option<(Vec<CurlFormField>, Vec<CurlFormFile>)>,
}

pub fn build_curl_bash_cmd(request_params: &RequestParams) -> String {
    build_curl(&request_from_params(request_params), CurlShell::Posix)
}

pub fn build_curl_win_cmd(request_params: &RequestParams) -> String {
    build_curl(&request_from_params(request_params), CurlShell::Windows)
}

/// The command text of a request for the given shell.
pub fn build_curl(request: &CurlRequest, shell: CurlShell) -> String {
    let quote = |value: &str| match shell {
        CurlShell::Posix => quote_posix(value),
        CurlShell::Windows => quote_windows(value),
    };
    let executable = match shell {
        CurlShell::Posix => "curl",
        CurlShell::Windows => "curl.exe",
    };
    // cmd.exe needs ` ^` before every newline so the lines are one command.
    let joiner = match shell {
        CurlShell::Posix => " ",
        CurlShell::Windows => " ^\r\n",
    };

    let method_part = format!("--request {}", request.method.to_uppercase());
    let multipart = request.multipart.as_ref();
    // curl sets its own boundary for `--form`, so a Content-Type from the table would
    // only contradict it.
    let header_parts: Vec<String> = request
        .headers
        .iter()
        .filter(|header| !header.name.trim().is_empty())
        .filter(|header| !(multipart.is_some() && header.name.eq_ignore_ascii_case("content-type")))
        .map(|header| format!("-H {}", quote(&format!("{}: {}", header.name, header.value))))
        .collect();

    let body_parts: Vec<String> = match multipart {
        Some((fields, files)) => multipart_parts(fields, files, &quote),
        None if !request.body.is_empty() => {
            vec![format!("--data-raw {}", quote(&request.body))]
        }
        None => Vec::new(),
    };

    // cmd.exe is picky about the URL token position, so it goes right after curl.exe.
    let parts: Vec<String> = match shell {
        CurlShell::Posix => {
            let mut parts = vec![executable.to_owned(), method_part];
            parts.extend(header_parts);
            parts.extend(body_parts);
            parts.push(quote(&request.url));
            parts
        }
        CurlShell::Windows => {
            let mut parts = vec![format!("{} {}", executable, quote(&request.url)), method_part];
            parts.extend(header_parts);
            parts.extend(body_parts);
            parts
        }
    };

    parts.join(joiner)
}

/// `-F` parts for a multipart body. `--form-string` is not used because curl would
/// then refuse a `@` at the start of a value.
fn multipart_parts(
    fields: &[CurlFormField],
    files: &[CurlFormFile],
    quote: &impl Fn(&str) -> String,
) -> Vec<String> {
    let mut parts = Vec::new();

    for field in fields {
        let name = field.name.trim();
        if name.is_empty() {
            continue;
        }
        parts.push(format!("--form {}", quote(&format!("{}={}", name, field.value))));
    }

    for file in files {
        let name = file.name.trim();
        if name.is_empty() {
            continue;
        }
        // A file picked through the browser input never reveals its local path, so the
        // filename stands in for it: the exported command still names the part, and the
        // path can be corrected before the command runs. An imported `-F` keeps the path
        // of the command it came from.
        let path =
            if file.path.trim().is_empty() { file.filename.trim() } else { file.path.trim() };
        if path.is_empty() {
            continue;
        }
        let filename = file.filename.trim();
        let alias = if !filename.is_empty() && filename != basename_of(path) {
            format!(";filename={}", filename)
        } else {
            String::new()
        };
        parts.push(format!("--form {}", quote(&format!("{}=@{}{}", name, path, alias))));
    }

    parts
}

/// A POSIX single-quoted argument; the only character that needs work is the quote
/// itself.
fn quote_posix(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Quotes an argument for cmd.exe. Plain double quotes delimit the argument, and the
/// cmd.exe/CRT argv parser turns `\"` into a literal quote inside them; `^"value^"` is
/// deliberately not used because it does not enter cmd quoting mode, so `&` would split
/// the command. `%` stays single: interactive cmd.exe keeps it literal, which preserves
/// percent-encoded URLs (batch files need manual `%%`). Newlines inside a value would
/// break the command, so they collapse to spaces.
fn quote_windows(value: &str) -> String {
    let mut inner = String::with_capacity(value.len());
    let mut previous_break = false;
    for character in value.chars() {
        match character {
            '\r' | '\n' => {
                if !previous_break {
                    inner.push(' ');
                }
                previous_break = true;
                continue;
            }
            '\\' => inner.push_str("\\\\"),
            '"' => inner.push_str("\\\""),
            _ => inner.push(character),
        }
        previous_break = false;
    }
    format!("\"{}\"", inner)
}

/// Last path segment of a POSIX or Windows path.
fn basename_of(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    match trimmed.rfind(['/', '\\']) {
        Some(index) => &trimmed[index + 1..],
        None => trimmed,
    }
}

/// Reads the live request into the plain shape the builder works on.
pub fn request_from_params(request_params: &RequestParams) -> CurlRequest {
    let body_type = request_params.body_type().get_untracked();
    let body = match body_type {
        RequestBodyKind::Text | RequestBodyKind::Json | RequestBodyKind::Xml => {
            request_params.body().get_untracked()
        }
        RequestBodyKind::Formencoded => request_params
            .body_formencoded()
            .get_untracked()
            .to_urlencoded_string()
            .unwrap_or_default(),
        // A multipart body is assembled from its rows, never from the text buffer.
        RequestBodyKind::Multipart => String::new(),
    };

    let multipart = (body_type == RequestBodyKind::Multipart).then(|| {
        let fields = request_params
            .body_multipart()
            .get_untracked()
            .iter()
            .map(|field| CurlFormField {
                name: field.name().get_untracked(),
                value: field.value().get_untracked(),
            })
            .collect();
        let files = request_params
            .multipart_files()
            .get_untracked()
            .iter()
            .map(|file| CurlFormFile {
                name: file.name().get_untracked(),
                path: file.path().get_untracked(),
                filename: file.filename().get_untracked(),
            })
            .collect();
        (fields, files)
    });

    CurlRequest {
        method: request_params.method().get_untracked(),
        url: request_params.url().get_untracked(),
        headers: request_params
            .headers()
            .get_untracked()
            .iter()
            .map(|header| CurlHeader {
                name: header.name().get_untracked(),
                value: header.value().get_untracked(),
            })
            .collect(),
        body,
        multipart,
    }
}

#[cfg(test)]
mod curl_builder_tests {
    use super::*;
    use crate::{
        common::curl_parser::parser::parse_curl_cmd,
        domain::rest_client::model::request_body_form::encode_form_rows,
    };

    fn json_request() -> CurlRequest {
        CurlRequest {
            method: "POST".to_owned(),
            url: "https://example.com/api".to_owned(),
            headers: vec![CurlHeader {
                name: "Accept".to_owned(),
                value: "application/json".to_owned(),
            }],
            body: "{\"a\":\"it's\"}".to_owned(),
            multipart: None,
        }
    }

    #[test]
    fn posix_command_is_one_line() {
        assert_eq!(
            build_curl(&json_request(), CurlShell::Posix),
            "curl --request POST -H 'Accept: application/json' --data-raw '{\"a\":\"it'\\''s\"}' 'https://example.com/api'"
        );
    }

    #[test]
    fn windows_command_is_joined_with_carets() {
        let request = CurlRequest {
            method: "GET".to_owned(),
            url: "http://127.0.0.1:3005/test_json".to_owned(),
            headers: vec![
                CurlHeader { name: "Accept".to_owned(), value: "application/json".to_owned() },
                CurlHeader { name: "Accept-Language".to_owned(), value: "ru".to_owned() },
            ],
            body: String::new(),
            multipart: None,
        };
        assert_eq!(
            build_curl(&request, CurlShell::Windows),
            "curl.exe \"http://127.0.0.1:3005/test_json\" ^\r\n--request GET ^\r\n-H \"Accept: application/json\" ^\r\n-H \"Accept-Language: ru\""
        );
    }

    #[test]
    fn windows_escapes_quotes_and_keeps_percent_signs() {
        let request = CurlRequest {
            method: "POST".to_owned(),
            url: "https://example.com/api?q=100%".to_owned(),
            headers: vec![CurlHeader { name: "X Note".to_owned(), value: "say \"hi\"".to_owned() }],
            body: "{\"a\":1}".to_owned(),
            multipart: None,
        };
        let command = build_curl(&request, CurlShell::Windows);
        assert!(command.contains("curl.exe \"https://example.com/api?q=100%\""));
        assert!(command.contains("-H \"X Note: say \\\"hi\\\"\""));
        assert!(command.contains("--data-raw \"{\\\"a\\\":1}\""));
    }

    #[test]
    fn windows_collapses_newlines_in_a_value() {
        let request = CurlRequest {
            method: "POST".to_owned(),
            url: "https://example.com/api".to_owned(),
            headers: Vec::new(),
            body: "line one\r\nline two".to_owned(),
            multipart: None,
        };
        assert!(
            build_curl(&request, CurlShell::Windows).contains("--data-raw \"line one line two\"")
        );
    }

    #[test]
    fn reads_back_its_own_command() {
        let command = build_curl(&json_request(), CurlShell::Posix);
        let parsed = parse_curl_cmd(&command).expect("parses");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.url, "https://example.com/api");
        assert_eq!(parsed.headers, vec![("Accept".to_owned(), "application/json".to_owned())]);
        assert_eq!(parsed.body, "{\"a\":\"it's\"}");
    }

    #[test]
    fn reads_back_its_own_windows_command() {
        let command = build_curl(&json_request(), CurlShell::Windows);
        let parsed = parse_curl_cmd(&command).expect("parses");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.url, "https://example.com/api");
        assert_eq!(parsed.headers, vec![("Accept".to_owned(), "application/json".to_owned())]);
        assert_eq!(parsed.body, "{\"a\":\"it's\"}");
    }

    #[test]
    fn round_trips_a_multipart_request() {
        let request = CurlRequest {
            method: "POST".to_owned(),
            url: "https://example.com/upload".to_owned(),
            headers: vec![CurlHeader { name: "X-Trace".to_owned(), value: "one".to_owned() }],
            body: String::new(),
            multipart: Some((
                vec![CurlFormField { name: "note".to_owned(), value: "with ' quote".to_owned() }],
                vec![CurlFormFile {
                    name: "doc".to_owned(),
                    path: "/tmp/a.pdf".to_owned(),
                    filename: "alias.pdf".to_owned(),
                }],
            )),
        };
        let command = build_curl(&request, CurlShell::Posix);
        assert_eq!(
            command,
            "curl --request POST -H 'X-Trace: one' --form 'note=with '\\'' quote' --form 'doc=@/tmp/a.pdf;filename=alias.pdf' 'https://example.com/upload'"
        );
        let parsed = parse_curl_cmd(&command).expect("parses");
        assert_eq!(parsed.multipart, vec![("note".to_owned(), "with ' quote".to_owned())]);
        assert_eq!(parsed.files.len(), 1);
        assert_eq!(parsed.files[0].path, "/tmp/a.pdf");
        assert_eq!(parsed.files[0].filename, "alias.pdf");
        assert_eq!(parsed.headers, vec![("X-Trace".to_owned(), "one".to_owned())]);
    }

    #[test]
    fn drops_a_hand_typed_content_type_for_multipart() {
        let request = CurlRequest {
            method: "POST".to_owned(),
            url: "https://example.com/upload".to_owned(),
            headers: vec![
                CurlHeader { name: "Content-Type".to_owned(), value: "text/plain".to_owned() },
                CurlHeader { name: "Accept".to_owned(), value: "*/*".to_owned() },
            ],
            body: String::new(),
            multipart: Some((Vec::new(), Vec::new())),
        };
        let command = build_curl(&request, CurlShell::Posix);
        assert!(!command.contains("text/plain"));
        assert!(command.contains("-H 'Accept: */*'"));
    }

    #[test]
    fn encodes_a_form_body_like_url_search_params() {
        let request = CurlRequest {
            method: "POST".to_owned(),
            url: "https://example.com/api".to_owned(),
            headers: Vec::new(),
            body: encode_form_rows(&[
                ("q".to_owned(), "a b".to_owned()),
                ("sym".to_owned(), "a&b=c*~._-".to_owned()),
                ("  ".to_owned(), "dropped".to_owned()),
            ]),
            multipart: None,
        };
        assert_eq!(
            build_curl(&request, CurlShell::Posix),
            "curl --request POST --data-raw 'q=a+b&sym=a%26b%3Dc*%7E._-' 'https://example.com/api'"
        );
    }

    #[test]
    fn skips_a_nameless_field_and_a_file_without_any_name() {
        let request = CurlRequest {
            method: "POST".to_owned(),
            url: "https://example.com/upload".to_owned(),
            headers: Vec::new(),
            body: String::new(),
            multipart: Some((
                vec![
                    CurlFormField { name: "   ".to_owned(), value: "dropped".to_owned() },
                    CurlFormField { name: "kept".to_owned(), value: "v".to_owned() },
                ],
                vec![CurlFormFile {
                    name: "doc".to_owned(),
                    path: String::new(),
                    filename: "a.pdf".to_owned(),
                }],
            )),
        };
        let command = build_curl(&request, CurlShell::Posix);
        assert!(!command.contains("dropped"));
        // A browser-picked row has no path, so the filename stands in for it.
        assert!(command.contains("--form 'doc=@a.pdf'"));
    }
}
