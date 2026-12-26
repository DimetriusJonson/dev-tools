use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    response::IntoResponse,
};
use http::HeaderValue;
#[cfg(feature = "db")]
use model::share_file::share_file_retention::{
    DEFAULT_RETENTION, normalize_retention, retention_days,
};
use model::share_file::{
    share_file_info_dto::ShareFileInfoDto, share_file_server::ShareFileServerDto,
};
use nanoid::nanoid;

#[cfg(feature = "db")]
use crate::common::dev_utils::build_content_disposition;
use crate::common::{
    app_error::AppError,
    app_state::AppState,
    compress_utils::compress_bytes,
    dev_utils::{extract_uri_query_params, is_mime_image},
    image_utils::{convert_image_data_to_jpg, create_image_thumbnail},
    net_utils::get_local_addrs,
};

pub const DEFAULT_CONTENT_TYPE: &str = "application/octet-stream";
pub const MIME_IMAGE_JPG: &str = "image/jpeg";

/// Upper bound for buffering the remote `/share_file_info` JSON in no-db mode;
/// the DTO is tiny, so 1 MiB is far above any legitimate response.
#[cfg(not(feature = "db"))]
const SHARE_FILE_INFO_MAX_BODY_SIZE: usize = 1024 * 1024;

pub struct ShareFileUploadData {
    pub file_data: Vec<u8>,
    pub image_thumbnail: Option<Vec<u8>>,
    pub mime_type: String,
    pub external_id: String,
    pub file_name: String,
}

#[cfg(feature = "db")]
pub async fn share_file_upload(
    State(app_state): State<AppState>,
    request: Request,
) -> Result<String, AppError> {
    let pool = app_state.pool.expect("No db pool");
    crate::db::share_files_db::delete_old_share_files_in_db(&pool).await?;

    let uri = request.uri().clone();
    let params = extract_uri_query_params(&uri);
    let file_name = params
        .get("file_name")
        .ok_or(AppError::BadRequest("parameter 'file_name' is empty".to_owned()))?;

    let prepared_data = share_file_prepare_for_upload(request, file_name, 5 * 1024 * 1024).await?;

    // A missing or unknown retention falls back to the default instead of storing a row
    // forever by accident.
    let retention = params
        .get("retention")
        .map(|value| normalize_retention(value))
        .unwrap_or(DEFAULT_RETENTION);

    // The recipient may only remove the file when the uploader checked the matching
    // checkbox on /share; anything else (a missing or unparseable value) stays false.
    let remove_on_download = params
        .get("remove_on_download")
        .and_then(|value| value.parse::<bool>().ok())
        .unwrap_or(false);

    crate::db::share_files_db::create_share_file_in_db(
        &prepared_data.external_id,
        file_name,
        &prepared_data.mime_type,
        prepared_data.file_data,
        prepared_data.image_thumbnail,
        retention_days(retention),
        remove_on_download,
        &pool,
    )
    .await?;

    Ok(prepared_data.external_id)
}

#[cfg(not(feature = "db"))]
pub async fn share_file_upload(
    State(app_state): State<AppState>,
    request: Request,
) -> Result<impl IntoResponse, AppError> {
    crate::app_router::proxy_request_to_remote(request, app_state).await
}

pub async fn share_file_prepare_for_upload(
    request: Request,
    file_name: &str,
    max_file_size: i32,
) -> Result<ShareFileUploadData, AppError> {
    let headers = request.headers().clone();
    let bytes = to_bytes(request.into_body(), max_file_size as usize).await?;
    let mut file_data = bytes.to_vec();
    let image_thumbnail;

    let default_content_type = HeaderValue::from_static(DEFAULT_CONTENT_TYPE);
    let mut content_type =
        headers.get("content-type").unwrap_or(&default_content_type).to_str()?.to_owned();

    if is_mime_image(&content_type) {
        image_thumbnail = Some(create_image_thumbnail(&file_data, 300, 300)?);
        if content_type != MIME_IMAGE_JPG {
            file_data = convert_image_data_to_jpg(&file_data)?;
            content_type = MIME_IMAGE_JPG.to_owned();
        }
    } else {
        image_thumbnail = None;
        file_data = compress_bytes(&file_data)?;
    }

    let external_id = nanoid!();

    Ok(ShareFileUploadData {
        file_data,
        image_thumbnail,
        mime_type: content_type,
        external_id,
        file_name: file_name.to_owned(),
    })
}

#[cfg(feature = "db")]
pub async fn share_file_download(
    State(app_state): State<AppState>,
    request: Request,
) -> Result<impl IntoResponse, AppError> {
    use crate::common::compress_utils::decompress_bytes;

    let pool = app_state.pool.expect("No db pool");
    let params = extract_uri_query_params(request.uri());
    let external_id =
        params.get("id").ok_or(AppError::BadRequest("parameter 'id' is empty".to_owned()))?;
    let thumbnail = params
        .get("thumbnail")
        .map(|v| v.parse::<bool>().ok())
        .unwrap_or_default()
        .unwrap_or_default();
    let remove: bool = params
        .get("remove")
        .map(|v| v.parse::<bool>().ok())
        .unwrap_or_default()
        .unwrap_or_default();
    if thumbnail {
        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::CACHE_CONTROL, "public, max-age=3600".parse()?);

        let image_thumbnail =
            crate::db::share_files_db::get_share_file_thumbnail_from_db(external_id, &pool).await?;
        if let Some(image_thumbnail) = image_thumbnail {
            headers.insert(http::header::CONTENT_TYPE, MIME_IMAGE_JPG.parse()?);
            Ok((headers, image_thumbnail).into_response())
        } else {
            headers.insert(http::header::CONTENT_TYPE, DEFAULT_CONTENT_TYPE.parse()?);
            Ok((headers, vec![]).into_response())
        }
    } else {
        let share_file = crate::db::share_files_db::get_share_file_from_db(external_id, &pool)
            .await?
            .ok_or(AppError::NotFound("Not found file".to_owned()))?;

        // Removal is only allowed when the uploader checked the matching checkbox;
        // a hand-built `remove=true` URL must not delete someone else's file.
        if remove && !share_file.remove_on_download {
            return Err(AppError::BadRequest(
                "This file is not allowed to be removed after download".to_owned(),
            ));
        }

        let mut mime_type = share_file.mime_type;
        if mime_type.is_empty() {
            mime_type = DEFAULT_CONTENT_TYPE.to_owned();
        }

        let mut file_data = share_file.file_data;
        if !is_mime_image(&mime_type) {
            file_data = decompress_bytes(file_data)?;
        }

        let mut headers = http::HeaderMap::new();
        headers.insert(http::header::CACHE_CONTROL, "public, max-age=3600".parse()?);
        headers.insert(http::header::CONTENT_TYPE, mime_type.parse()?);
        headers.insert(
            http::header::CONTENT_DISPOSITION,
            build_content_disposition(&share_file.file_name)?,
        );

        if remove {
            crate::db::share_files_db::delete_share_file_from_db(external_id, &pool).await?;
        }

        Ok((headers, file_data).into_response())
    }
}

#[cfg(not(feature = "db"))]
pub async fn share_file_download(
    State(app_state): State<AppState>,
    request: Request,
) -> Result<impl IntoResponse, AppError> {
    crate::app_router::proxy_request_to_remote(request, app_state).await
}

#[cfg(feature = "db")]
pub async fn share_file_info(
    State(app_state): State<AppState>,
    request: Request,
) -> Result<Json<ShareFileInfoDto>, AppError> {
    let pool = app_state.pool.expect("No db pool");
    let params = extract_uri_query_params(request.uri());
    let external_id =
        params.get("id").ok_or(AppError::BadRequest("parameter 'id' is empty".to_owned()))?;

    Ok(Json(share_file_info_from_db(external_id, &pool).await?))
}

#[cfg(feature = "db")]
async fn share_file_info_from_db(
    external_id: &str,
    pool: &crate::db::DbPool,
) -> Result<ShareFileInfoDto, AppError> {
    if let Some(share_file_info) =
        crate::db::share_files_db::get_share_file_info_from_db(external_id, pool).await?
    {
        let is_image = is_mime_image(&share_file_info.mime_type);
        Ok(ShareFileInfoDto::new(
            share_file_info.file_name,
            share_file_info.mime_type,
            is_image,
            share_file_info.file_size,
            share_file_info.remove_on_download,
        ))
    } else {
        Err(AppError::NotFound("Not found file".to_owned()))
    }
}

#[cfg(not(feature = "db"))]
pub async fn share_file_info(
    State(app_state): State<AppState>,
    request: Request,
) -> Result<impl IntoResponse, AppError> {
    crate::app_router::proxy_request_to_remote(request, app_state).await
}

#[axum::debug_handler]
pub async fn share_file_custom_servers_handler(
    State(app_state): State<AppState>,
) -> Result<Json<Vec<ShareFileServerDto>>, AppError> {
    if app_state.pool.is_some() {
        return Ok(Json(Vec::new()));
    }

    let addrs = get_local_addrs()?;
    let site_addr = app_state.leptos_options.site_addr;

    Ok(Json(
        addrs
            .iter()
            .map(|a| {
                ShareFileServerDto::new(
                    format!("http://{}:{}", a.0.to_owned(), site_addr.port()),
                    format!("{} ({})", a.1, a.0),
                )
            })
            .collect(),
    ))
}

#[axum::debug_handler]
pub async fn share_file_info_ex_handler(
    State(app_state): State<AppState>,
    request: Request,
) -> Result<Json<ShareFileInfoDto>, AppError> {
    let params = extract_uri_query_params(request.uri());
    let id = params.get("id").ok_or(AppError::BadRequest("parameter 'id' is empty".to_owned()))?;
    let local =
        params.get("local").map(|v| v.parse::<bool>().ok()).unwrap_or_default().unwrap_or_default();

    if local {
        return Ok(Json(crate::app_router::share_local_file_router::share_local_file_info_data(
            id,
        )?));
    }

    Ok(Json(share_file_info_remote(app_state, id).await?))
}

/// `share_file_info_ex` used to self-request `127.0.0.1` over HTTP, which built a
/// default reqwest client (and its TLS verifier) even for a loopback URL. Resolve the
/// info in-process instead: the DB in `db` mode, the remote server without `db`.
#[cfg(feature = "db")]
async fn share_file_info_remote(
    app_state: AppState,
    external_id: &str,
) -> Result<ShareFileInfoDto, AppError> {
    let pool = app_state.pool.expect("No db pool");
    share_file_info_from_db(external_id, &pool).await
}

#[cfg(not(feature = "db"))]
async fn share_file_info_remote(
    app_state: AppState,
    external_id: &str,
) -> Result<ShareFileInfoDto, AppError> {
    let request = Request::builder()
        .method(http::Method::GET)
        .uri(format!("/share_file_info?id={}", urlencoding::encode(external_id)))
        .body(axum::body::Body::empty())?;

    let response = crate::app_router::proxy_request_to_remote(request, app_state).await?;
    let status = response.status();
    let body = to_bytes(response.into_body(), SHARE_FILE_INFO_MAX_BODY_SIZE).await?;

    if status.is_success() {
        Ok(serde_json::from_slice(&body)?)
    } else if status == http::StatusCode::NOT_FOUND {
        Err(AppError::NotFound(String::from_utf8_lossy(&body).into_owned()))?
    } else {
        Err(AppError::SystemError(String::from_utf8_lossy(&body).into_owned()))?
    }
}
