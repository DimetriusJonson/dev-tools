use crate::common::app_error::AppError;
use axum::{
    body::Body,
    extract::Request,
    http::{StatusCode, header},
    response::IntoResponse,
};
use futures_util::StreamExt;

use crate::common::dev_utils::extract_uri_query_params;

pub async fn format_json_handler(request: Request) -> Result<impl IntoResponse, AppError> {
    let params = extract_uri_query_params(request.uri());
    let ident: usize = params.get("ident").unwrap_or(&"4").parse()?;

    let body = process_json_data(request.into_body(), ident).await?;

    let response = axum::http::Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)?;

    Ok(response)
}

#[cfg(not(target_os = "windows"))]
async fn process_json_data(body: Body, ident: usize) -> Result<Body, anyhow::Error> {
    use futures_util::stream::once;
    use model::util::json_formatter::JsonFormatter;

    let mut formatter = JsonFormatter::new(ident);
    // The formatted chunks keep streaming; the trailing newline is appended exactly
    // once, after the last chunk — a newline per chunk would land inside string
    // literals and corrupt the JSON.
    let output_stream = body
        .into_data_stream()
        .map(move |result| result.map(|chunk| formatter.format_bytes(chunk)))
        .chain(once(async { Ok::<_, axum::Error>(JsonFormatter::finish()) }));

    Ok(Body::from_stream(output_stream))
}

#[cfg(target_os = "windows")]
async fn process_json_data(body: Body, ident: usize) -> Result<Body, anyhow::Error> {
    let request_body_bytes = axum::body::to_bytes(body, usize::MAX).await?;

    let mut formatter = model::util::json_formatter::JsonFormatter::new(ident);
    let mut formatted = formatter.format_bytes(request_body_bytes).to_vec();
    formatted.extend_from_slice(&model::util::json_formatter::JsonFormatter::finish());

    Ok(Body::from(formatted))
}
