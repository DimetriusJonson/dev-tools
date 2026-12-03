use crate::common::curl_parser::{parsed_request::CurlBodyType, parser::parse_curl_cmd};

#[test]
fn posix_json() {
    let parsed = parse_curl_cmd(
        "curl 'https://example.com/api?x=1' \\\n  -X POST \\\n  -H 'Accept: application/json' \\\n  -H 'Content-Type: application/json' \\\n  --data-raw '{\"name\":\"John\"}'",
    )
    .expect("parses");
    assert_eq!(parsed.method, "POST");
    assert_eq!(parsed.url, "https://example.com/api?x=1");
    assert_eq!(parsed.body, "{\"name\":\"John\"}");
    assert_eq!(parsed.body_type, CurlBodyType::Json);
    assert_eq!(
        parsed.headers,
        vec![
            ("Accept".to_owned(), "application/json".to_owned()),
            ("Content-Type".to_owned(), "application/json".to_owned())
        ]
    );
}

#[test]
fn urlencoded_form() {
    let parsed = parse_curl_cmd(
        "curl.exe \"https://example.com/login\" -X POST -H \"Content-Type: application/x-www-form-urlencoded\" --data \"user=a&pass=b\"",
    )
    .expect("parses");
    assert_eq!(parsed.url, "https://example.com/login");
    assert_eq!(parsed.body_type, CurlBodyType::Form);
    assert_eq!(parsed.body, "");
    assert_eq!(
        parsed.form,
        vec![("user".to_owned(), "a".to_owned()), ("pass".to_owned(), "b".to_owned())]
    );
}

#[test]
fn caret_quoted() {
    let parsed = parse_curl_cmd(
        "curl.exe ^\"http://example.com/x?a=1&b=2^\" ^\r\n-H ^\"X Pct: 100%%^\" ^\r\n-H ^\"Accept: application/json^\"",
    )
    .expect("parses");
    assert_eq!(parsed.url, "http://example.com/x?a=1&b=2");
    assert_eq!(
        parsed.headers,
        vec![
            ("X Pct".to_owned(), "100%".to_owned()),
            ("Accept".to_owned(), "application/json".to_owned())
        ]
    );
}

#[test]
fn ansi_c() {
    let parsed = parse_curl_cmd(
        "curl $'https://example.com/api?q=1&x=2' --request POST -H $'Content-Type: application/json' --data-raw $'{\"a\":1}\\n{\"b\":2}\\tend'",
    )
    .expect("parses");
    assert_eq!(parsed.url, "https://example.com/api?q=1&x=2");
    assert_eq!(parsed.method, "POST");
    assert_eq!(parsed.body, "{\"a\":1}\n{\"b\":2}\tend");
}

#[test]
fn escaped_json() {
    let parsed = parse_curl_cmd(
        "curl 'https://example.com/api' -X POST -H 'Content-Type: application/json' --data-raw '{\\\"name\\\":\\\"John\\\",\\n\\\"age\\\":30}'",
    )
    .expect("parses");
    assert_eq!(parsed.body_type, CurlBodyType::Json);
    assert_eq!(parsed.body, "{\"name\":\"John\",\n\"age\":30}");
}

#[test]
fn keeps_json_escapes() {
    let parsed = parse_curl_cmd(
        "curl 'https://example.com/api' -X POST -H 'Content-Type: application/json' --data-raw '{\"note\":\"line1\\nline2\",\"quote\":\"say \\\"hi\\\"\"}'",
    )
    .expect("parses");
    assert_eq!(parsed.body, "{\"note\":\"line1\\nline2\",\"quote\":\"say \\\"hi\\\"\"}");
}

#[test]
fn multiline_body() {
    let parsed =
        parse_curl_cmd("curl 'https://example.com/api' --data-raw 'SELECT\\nfirst\nsecond'")
            .expect("parses");
    assert_eq!(parsed.body, "SELECT\\nfirst\nsecond");
}

#[test]
fn empty_args() {
    let parsed =
        parse_curl_cmd("curl -H '' --data-raw '' 'https://example.com/api'").expect("parses");
    assert_eq!(parsed.url, "https://example.com/api");
    assert_eq!(parsed.method, "GET");
    assert!(parsed.headers.is_empty());
    assert_eq!(parsed.body, "");
}

#[test]
fn bare_url() {
    let parsed = parse_curl_cmd("curl https://example.com/health").expect("parses");
    assert_eq!(parsed.method, "GET");
}

#[test]
fn rejects_other() {
    assert!(parse_curl_cmd("wget https://example.com").is_none());
}

#[test]
fn auth_cookie_and_urlencode() {
    let parsed = parse_curl_cmd(
        "curl 'https://example.com/x' -u 'user:pa ss' -b 'aid=1; sid=2' --data-urlencode 'name=a b' --data-urlencode 'raw&text'",
    )
    .expect("parses");
    assert_eq!(
        parsed.headers,
        vec![
            ("Authorization".to_owned(), "Basic dXNlcjpwYSBzcw==".to_owned()),
            ("Cookie".to_owned(), "aid=1; sid=2".to_owned())
        ]
    );
    // Without a form content type the payload is only text, exactly like the reference
    // parser: the `--data-urlencode` escapes are written back as a body.
    assert_eq!(parsed.body_type, CurlBodyType::Text);
    assert_eq!(parsed.body, "name=a%20b&raw%26text");
}

fn multipart_dump(boundary: &str) -> String {
    [
        format!("--{}\r\nContent-Disposition: form-data; name=\"action\"\r\n\r\nsave", boundary),
        format!("--{}\r\nContent-Disposition: form-data; name=\"code\"\r\n\r\n", boundary),
        format!("--{}\r\nContent-Disposition: form-data; name=\"note\"\r\n\r\nНК Роснефть", boundary),
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"doc\"; filename=\"отчёт.pdf\"\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.4",
            boundary
        ),
        format!("--{}--\r\n", boundary),
    ]
    .join("\r\n")
}

#[test]
fn multipart_from_data_raw() {
    let boundary = "----WebKitFormBoundaryabc";
    let dump = multipart_dump(boundary);
    let parsed = parse_curl_cmd(&format!(
        "curl 'https://example.com/upload' -H 'content-type: multipart/form-data; boundary={}' --data-raw '{}'",
        boundary, dump
    ))
    .expect("parses");
    assert_eq!(parsed.body_type, CurlBodyType::Multipart);
    assert_eq!(parsed.body, "");
    assert!(parsed.headers.iter().all(|(name, _)| name != "content-type"));
    assert_eq!(
        parsed.multipart,
        vec![
            ("action".to_owned(), "save".to_owned()),
            ("code".to_owned(), "".to_owned()),
            ("note".to_owned(), "НК Роснефть".to_owned())
        ]
    );
    assert_eq!(parsed.files.len(), 1);
    assert_eq!(parsed.files[0].name, "doc");
    assert_eq!(parsed.files[0].filename, "отчёт.pdf");
}

#[test]
fn multipart_multiline_value() {
    let parsed = parse_curl_cmd(
        "curl 'https://example.com/u' --data-raw '--abc\r\nContent-Disposition: form-data; name=\"msg\"\r\n\r\nline one\r\nline two\r\n--abc--\r\n'",
    )
    .expect("parses");
    assert_eq!(parsed.multipart, vec![("msg".to_owned(), "line one\r\nline two".to_owned())]);
}

#[test]
fn multipart_extended_filename() {
    let body = [
        "--B-1",
        "content-disposition: form-data; name=\"doc\"; filename=\"fallback.pdf\"; filename*=UTF-8''%E6%8A%A5%E5%91%8A.pdf",
        "content-type: application/pdf",
        "",
        "<bytes>",
        "--B-1",
        "content-disposition: form-data; name=plain",
        "",
        "value",
        "--B-1--",
        "",
    ]
    .join("\r\n");
    // The payload itself holds `''`, which a POSIX single-quoted argument would swallow.
    let parsed = parse_curl_cmd(&format!("curl \"https://example.com/u\" --data-raw \"{}\"", body))
        .expect("parses");
    assert_eq!(parsed.files.len(), 1);
    assert_eq!(parsed.files[0].filename, "报告.pdf");
    assert_eq!(parsed.multipart, vec![("plain".to_owned(), "value".to_owned())]);
}

#[test]
fn form_data_mention_stays_text() {
    let parsed = parse_curl_cmd(
        "curl 'https://example.com/log' --data-raw 'Content-Disposition: form-data; name=\"a\"'",
    )
    .expect("parses");
    assert_eq!(parsed.body_type, CurlBodyType::Text);
    assert!(parsed.multipart.is_empty());
    assert_eq!(parsed.body, "Content-Disposition: form-data; name=\"a\"");
}

#[test]
fn form_flags() {
    let parsed = parse_curl_cmd(
        "curl 'https://example.com/upload' -F 'note=with '\"'\"' quote' -F 'doc=@/tmp/a.pdf;filename=alias.pdf'",
    )
    .expect("parses");
    assert_eq!(parsed.body_type, CurlBodyType::Multipart);
    assert_eq!(parsed.multipart, vec![("note".to_owned(), "with ' quote".to_owned())]);
    assert_eq!(parsed.files.len(), 1);
    assert_eq!(parsed.files[0].path, "/tmp/a.pdf");
    assert_eq!(parsed.files[0].filename, "alias.pdf");
}

#[test]
fn cmd_wrapped_multipart() {
    let boundary = "----WebKitFormBoundaryabc";
    let cmd_body =
        multipart_dump(boundary).replace('\r', "^\r").replace('"', "^\\^\"").replace('%', "%%");
    let command = format!(
        "curl --url ^\"https://example.com/register^\" ^\r\n  -H ^\"cache-control: no-cache^\" ^\r\n  -H ^\"content-type: multipart/form-data; boundary={}^\" ^\r\n  -H ^\"sec-ch-ua: ^\\^\"Google Chrome^\\^\"^\" ^\r\n  -b ^\"acs=100%%^|^;sid=^$9^\" ^\r\n  --data-raw ^\"{}\" ^\r\n",
        boundary, cmd_body
    );
    let parsed = parse_curl_cmd(&command).expect("parses");
    assert_eq!(parsed.url, "https://example.com/register");
    assert_eq!(parsed.body_type, CurlBodyType::Multipart);
    assert_eq!(parsed.multipart.len(), 3);
    assert_eq!(parsed.files.len(), 1);
}
