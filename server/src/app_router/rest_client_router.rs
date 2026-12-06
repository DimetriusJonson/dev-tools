use std::{
    str::FromStr,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    app_router::{dump_receiver::DUMP_REQUEST, global_vars_router::expand_variables},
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
use url::ParseError;

#[axum::debug_handler]
pub async fn rest_client_send_handler(
    State(app_state): State<AppState>,
    Json(request): Json<RestClientRequest>,
) -> Result<Json<RestClientResponse>, AppError> {
    // Plain values arrive with the request and secure ones come from the credential
    // store; both are expanded here, in one pass. A build without a store refuses
    // instead of sending a template literally.
    let (request, secrets) = expand_variables(&app_state, &request).await?;

    build_request(&request, Some(app_state.dump_port))?.send().await?;

    let start_time = SystemTime::now().duration_since(UNIX_EPOCH)?;
    let request_result = build_request(&request, None)?.send().await;
    let request_time =
        (SystemTime::now().duration_since(UNIX_EPOCH)? - start_time).as_millis() as u64;

    let masked_dump = || async {
        let dump = String::from_utf8_lossy(&DUMP_REQUEST.lock().await).to_string();
        mask_dump(&dump, &secrets)
    };

    match request_result {
        Ok(response) => {
            let status_code = response.status().as_u16();
            let content_length = response.content_length();

            let headers: Vec<(String, String)> = response
                .headers()
                .iter()
                .filter_map(|(key, value)| {
                    let key_str = key.as_str().to_string();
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
                        .with_request_raw(masked_dump().await)
                        .with_size(content_length)
                        .with_request_time(request_time),
                ));
            }

            if let Some(file_name) = resolve_content_disposition(&request, &response).await? {
                return Ok(Json(
                    RestClientResponse::default()
                        .with_status_code(status_code)
                        .with_headers(headers)
                        .with_body(RestClientResponseBody::Attachment(file_name))
                        .with_request_raw(masked_dump().await)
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
                    .with_request_raw(masked_dump().await)
                    .with_size(Some(content_length.unwrap_or(body_size)))
                    .with_request_time(request_time),
            ))
        }
        Err(err) => Ok(Json(
            RestClientResponse::default()
                .with_error(Some(err.to_string()))
                .with_request_raw(masked_dump().await)
                .with_request_time(request_time),
        )),
    }
}

async fn resolve_content_disposition(
    request: &RestClientRequest,
    response: &reqwest::Response,
) -> Result<Option<String>, AppError> {
    let content_disposition =
        response.headers().get(header::CONTENT_DISPOSITION).and_then(|val| val.to_str().ok());

    if let Some(content_disposition) = content_disposition {
        if let Some(file_name) = content_disposition
            .split(';')
            .find(|part| part.trim().starts_with("filename"))
            .and_then(|part| part.split('=').nth(1))
            .map(|name| name.trim().trim_matches('"').to_owned())
        {
            return Ok(Some(file_name));
        } else {
            return Ok(Some(
                Url::parse(request.url())?
                    .path_segments()
                    .and_then(|mut ps| ps.next_back())
                    .map(|s| s.to_owned())
                    .unwrap_or("unknown.file".to_owned()),
            ));
        };
    }
    Ok(None)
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
) -> Result<(String, String), ParseError> {
    let mut url = Url::parse(&url_str)?;
    let old_port = match url.port() {
        Some(port) => format!(":{}", port),
        None => "".to_owned(),
    };
    let old_host = format!("{}{}", url.host_str().unwrap_or_default().to_owned(), old_port);

    url.set_scheme("http").expect("Cant set url http scheme");
    url.set_host(Some("127.0.0.1")).expect("Cant set url 127.0.0.1 host");
    url.set_port(Some(dump_port)).unwrap_or_else(|_| panic!("Cant set url port {}", dump_port));

    Ok((url.to_string(), old_host))
}

pub async fn rest_client_attachment_download_handler(
    State(app_state): State<AppState>,
    Json(request): Json<RestClientRequest>,
) -> Result<Response<Body>, AppError> {
    let (request, _secrets) = expand_variables(&app_state, &request).await?;

    // One send only: the request must not hit the target twice, or a non-idempotent
    // download endpoint runs its side effects twice.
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
