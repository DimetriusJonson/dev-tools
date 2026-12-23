use std::{
    str::FromStr,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    app_router::global_vars_router::expand_variables,
    common::{app_error::AppError, app_state::AppState},
};
use axum::{
    Json,
    body::Body,
    extract::State,
    response::{IntoResponse, Response},
};
use http::{HeaderMap, HeaderName, HeaderValue, Method, header};
use model::{
    global_vars::mask_dump,
    restclient::{
        rest_client_request::RestClientRequest,
        rest_client_response::{RestClientResponse, RestClientResponseBody},
    },
};
use reqwest::{Client, RequestBuilder, Url};

#[axum::debug_handler]
pub async fn rest_client_send_handler(
    State(app_state): State<AppState>,
    Json(request): Json<RestClientRequest>,
) -> Result<Json<RestClientResponse>, AppError> {
    // Both the secure and the plain values arrive from the request; both are expanded
    // here, in one pass. A build without a credential store refuses to expand a
    // template literally.
    let (request, secrets) = expand_variables(&app_state, &request).await?;

    // The dump receiver echoes back the request it captured. Reading that response
    // here keeps every send's dump on its own connection, instead of a process-wide
    // buffer that concurrent sends would overwrite.
    let dump = build_request(&request, Some(app_state.dump_port))?
        .send()
        .await?
        .bytes()
        .await?;

    let start_time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let request_result = build_request(&request, None)?.send().await;
    let request_time =
        (SystemTime::now().duration_since(UNIX_EPOCH)? - start_time).as_millis() as u64;

    let dump_text = String::from_utf8_lossy(&dump);
    let masked_dump = || mask_dump(&dump_text, &secrets);

    match request_result {
        Ok(response) => {
            let status_code = response.status().as_u16();
            let content_length = response.content_length();

            let headers: Vec<(String, String)> = response
                .headers()
                .iter()
                .filter_map(|(key, value)| {
                    let key_str = key.to_string();
                    let val_str = value.to_str().ok()?.to_string();
                    Some((key_str, val_str))
                })
                .collect();

            if response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|val| val.to_str().ok())
                .map(|content_type| content_type.starts_with("image/"))
                .unwrap_or(false)
            {
                return Ok(Json(
                    RestClientResponse::default()
                        .with_status_code(status_code)
                        .with_headers(headers)
                        .with_body(RestClientResponseBody::Image)
                        .with_request_raw(masked_dump())
                        .with_size(content_length)
                        .with_request_time(request_time),
                ));
            }

            let content_disposition = response
                .headers()
                .get(header::CONTENT_DISPOSITION)
                .and_then(|val| val.to_str().ok());

            if let Some(file_name) = resolve_content_disposition(request.url(), content_disposition)
            {
                return Ok(Json(
                    RestClientResponse::default()
                        .with_status_code(status_code)
                        .with_headers(headers)
                        .with_body(RestClientResponseBody::Attachment(file_name))
                        .with_request_raw(masked_dump())
                        .with_size(content_length)
                        .with_request_time(request_time),
                ));
            }

            if let Some(content_length) = content_length
                && content_length > app_state.max_content_length
            {
                return Err(AppError::BadRequest(format!(
                    "Rest client send: The response size is too large (max={}, actual={}).",
                    app_state.max_content_length, content_length
                )));
            }

            let body = response.text().await?;
            let body_size = body.len() as u64;

            Ok(Json(
                RestClientResponse::default()
                    .with_status_code(status_code)
                    .with_headers(headers)
                    .with_body(RestClientResponseBody::Text(body))
                    .with_request_raw(masked_dump())
                    .with_size(Some(content_length.unwrap_or(body_size)))
                    .with_request_time(request_time),
            ))
        }
        Err(err) => Ok(Json(
            RestClientResponse::default()
                .with_error(Some(err.to_string()))
                .with_request_raw(masked_dump())
                .with_request_time(request_time),
        )),
    }
}

/// Extracts the download file name from a `Content-Disposition` header value.
///
/// Handles both the plain `filename` parameter and the RFC 5987/6266 extended
/// `filename*` form (`charset'language'percent-encoded value`), preferring the
/// extended one when both are present. Falls back to the last segment of the
/// request URL path, then to `unknown.file`.
fn resolve_content_disposition(request_url: &str, content_disposition: Option<&str>) -> Option<String> {
    let content_disposition = content_disposition?;

    let mut file_name = None;
    let mut file_name_extended = None;

    for parameter in content_disposition.split(';') {
        // Split on the first '=' only: the file name itself may contain '='.
        let Some((name, value)) = parameter.split_once('=') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim().trim_matches('"');

        match name {
            "filename" => {
                file_name.get_or_insert_with(|| value.to_owned());
            }
            "filename*" => {
                // charset'language'percent-encoded value, e.g. UTF-8''%D1%84%D0%B0%D0%B9%D0%BB.txt
                if let Some((_, rest)) = value.split_once('\'')
                    && let Some((_, encoded)) = rest.split_once('\'')
                    && let Ok(decoded) = urlencoding::decode(encoded)
                {
                    file_name_extended = Some(decoded.into_owned());
                }
            }
            _ => {}
        }
    }

    file_name_extended
        .or(file_name)
        .or_else(|| {
            Url::parse(request_url)
                .ok()
                .and_then(|url| {
                    url.path_segments()
                        .and_then(|mut segments| segments.next_back())
                        .filter(|segment| !segment.is_empty())
                        .map(str::to_owned)
                })
        })
        .or_else(|| Some("unknown.file".to_owned()))
}

fn build_request(
    request: &RestClientRequest,
    dump_port: Option<u16>,
) -> Result<RequestBuilder, AppError> {
    let method = Method::from_str(request.method())?;
    let mut headers = HeaderMap::new();
    for (name, value) in request.headers() {
        headers.insert(HeaderName::from_str(name)?, HeaderValue::from_str(value)?);
    }

    let url;
    if let Some(dump_port) = dump_port {
        let (new_url, old_host) = build_to_dump_receiver_url(request.url().to_owned(), dump_port)?;
        url = new_url;
        if !headers.contains_key(http::header::HOST) {
            headers.insert(http::header::HOST, HeaderValue::from_str(&old_host)?);
        }
    } else {
        url = request.url().to_owned();
    };

    Ok(Client::builder()
        .danger_accept_invalid_certs(true)
        .build()?
        .request(method, url)
        .headers(headers)
        .body(reqwest::Body::from(
            request.body_bytes().map_err(|err| AppError::BadRequest(err.to_string()))?,
        )))
}

fn build_to_dump_receiver_url(
    url_str: String,
    dump_port: u16,
) -> Result<(String, String), AppError> {
    let mut url = Url::parse(&url_str).map_err(|err| invalid_request_url(&url_str, &err))?;

    // Only http(s) URLs can be redirected through the dump receiver: other schemes
    // (mailto:, data:, file:, ...) have no capturable host, and rewriting them would
    // panic or produce garbage.
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::BadRequest(format!(
            "Rest client send: only http and https URLs can be sent, got '{url_str}'"
        )));
    }

    let old_port = url.port().map(|port| format!(":{port}")).unwrap_or_default();
    let old_host = format!("{}{}", url.host_str().unwrap_or_default(), old_port);

    // `set_scheme` and `set_port` fail with `()` (not a ParseError): the scheme is a
    // constant and the port comes from the receiver, so a failure here means the
    // request URL itself is unusable.
    url.set_scheme("http")
        .map_err(|_| invalid_request_url(&url_str, "scheme cannot be set to http"))?;
    url.set_host(Some("127.0.0.1"))
        .map_err(|err| invalid_request_url(&url_str, &err))?;
    url.set_port(Some(dump_port))
        .map_err(|_| invalid_request_url(&url_str, "dump receiver port cannot be set"))?;

    Ok((url.to_string(), old_host))
}

fn invalid_request_url(url_str: &str, err: impl std::fmt::Display) -> AppError {
    AppError::BadRequest(format!(
        "Rest client send: invalid request URL '{url_str}': {err}"
    ))
}

pub async fn rest_client_attachment_download_handler(
    State(app_state): State<AppState>,
    Json(request): Json<RestClientRequest>,
) -> Result<Response<Body>, AppError> {
    let (request, _secrets) = expand_variables(&app_state, &request).await?;

    // Send only once: the request must not hit the target twice, or a non-idempotent
    // download endpoint would run its side effects twice.
    let response = build_request(&request, None)?.send().await?;

    if let Some(content_length) = response.content_length()
        && content_length > app_state.max_content_length
    {
        return Err(AppError::BadRequest(format!(
            "Attachment dowload: The response size is too large (max={}, actual={}).",
            app_state.max_content_length, content_length
        )));
    }

    let response_status = response.status();

    let body = Body::from_stream(response.bytes_stream());
    Ok((response_status, body).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_receiver_url_rewrites_host_and_keeps_old_one() {
        let (new_url, old_host) =
            build_to_dump_receiver_url("http://example.com/api/data".to_owned(), 3000).unwrap();
        assert_eq!(new_url, "http://127.0.0.1:3000/api/data");
        assert_eq!(old_host, "example.com");
    }

    #[test]
    fn dump_receiver_url_keeps_explicit_port_in_old_host() {
        let (new_url, old_host) =
            build_to_dump_receiver_url("https://example.com:8443/api".to_owned(), 3000).unwrap();
        assert_eq!(new_url, "http://127.0.0.1:3000/api");
        assert_eq!(old_host, "example.com:8443");
    }

    #[test]
    fn dump_receiver_url_rejects_non_http_schemes() {
        for url in ["mailto:user@example.com", "data:text/plain,hello", "file:///etc/passwd"] {
            let err = build_to_dump_receiver_url(url.to_owned(), 3000).unwrap_err();
            assert!(
                matches!(err, AppError::BadRequest(_)),
                "expected BadRequest for {url}, got {err:?}"
            );
        }
    }

    #[test]
    fn content_disposition_plain_filename() {
        assert_eq!(
            resolve_content_disposition("http://x/", Some("attachment; filename=\"report.pdf\"")),
            Some("report.pdf".to_owned())
        );
    }

    #[test]
    fn content_disposition_filename_with_equals_sign() {
        // The old `split('=').nth(1)` truncated at the '=' inside the name.
        assert_eq!(
            resolve_content_disposition("http://x/", Some("attachment; filename=a=b.txt")),
            Some("a=b.txt".to_owned())
        );
    }

    #[test]
    fn content_disposition_prefers_extended_filename() {
        assert_eq!(
            resolve_content_disposition(
                "http://x/",
                Some("attachment; filename=\"fallback.txt\"; filename*=UTF-8''%D0%BE%D1%82%D1%87%D1%91%D1%82.txt")
            ),
            Some("отчёт.txt".to_owned())
        );
    }

    #[test]
    fn content_disposition_falls_back_to_url_path() {
        assert_eq!(
            resolve_content_disposition("http://example.com/files/report.pdf", Some("attachment")),
            Some("report.pdf".to_owned())
        );
        assert_eq!(
            resolve_content_disposition("http://example.com/", Some("attachment")),
            Some("unknown.file".to_owned())
        );
    }

    #[test]
    fn content_disposition_absent_header_is_not_an_attachment() {
        assert_eq!(resolve_content_disposition("http://example.com/a.pdf", None), None);
    }
}