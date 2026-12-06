use axum::{
    Json,
    body::to_bytes,
    extract::{Request, State},
    response::IntoResponse,
};
use http::{HeaderValue, StatusCode};
use model::share_file::{
    share_file_info_dto::ShareFileInfoDto, share_file_server::ShareFileServerDto,
};
#[cfg(feature = "db")]
use model::share_file::share_file_retention::{
    DEFAULT_RETENTION, normalize_retention, retention_days,
};
use nanoid::nanoid;

use crate::common::{
    app_error::AppError,
    app_state::AppState,
    compress_utils::compress_bytes,
    dev_utils::{extract_uri_query_params, is_mime_image},
    image_utils::{convert_image_data_to_jpg, create_image_thumbnail},
    net_utils::get_local_addrs,
};
#[cfg(feature = "db")]
use crate::common::dev_utils::build_content_disposition;

pub const DEFAULT_CONTENT_TYPE: &str = "application/octet-stream";
pub const MIME_IMAGE_JPG: &str = "image/jpeg";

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

    crate::db::share_files_db::create_share_file_in_db(
        &prepared_data.external_id,
        file_name,
        &prepared_data.mime_type,
        prepared_data.file_data,
        prepared_data.image_thumbnail,
        retention_days(retention),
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
        let share_file =
            crate::db::share_files_db::get_share_file_from_db(external_id, &pool)
                .await?
                .ok_or(AppError::NotFound("Not found file".to_owned()))?;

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
    if let Some(share_file_info) =
        crate::db::share_files_db::get_share_file_info_from_db(external_id, &pool).await?
    {
        let is_image = is_mime_image(&share_file_info.mime_type);
        Ok(Json(ShareFileInfoDto::new(
            share_file_info.file_name,
            share_file_info.mime_type,
            is_image,
            share_file_info.file_size,
        )))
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

    let site_addr = app_state.leptos_options.site_addr;

    let srv_name = if local { "share_local_file_info" } else { "share_file_info" };

    let response =
        reqwest::get(&format!(
            "http://127.0.0.1:{}/{}?id={}",
            site_addr.port(),
            srv_name,
            urlencoding::encode(id)
        ))
            .await?;

    if response.status().is_success() {
        Ok(Json(response.json::<ShareFileInfoDto>().await?))
    } else if response.status() == StatusCode::NOT_FOUND {
        Err(AppError::NotFound(response.text().await?))?
    } else {
        Err(AppError::SystemError(response.text().await?))?
    }
}
