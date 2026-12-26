use std::sync::LazyLock;

use crate::common::app_error::AppError;
use axum::{Json, extract::Request, response::IntoResponse};
use http::{HeaderMap, header};
use model::share_file::{
    share_file_info_dto::ShareFileInfoDto,
    share_file_retention::{DEFAULT_RETENTION, normalize_retention, retention_days},
};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::{
    app_router::share_file_router::{
        DEFAULT_CONTENT_TYPE, MIME_IMAGE_JPG, ShareFileUploadData, share_file_prepare_for_upload,
    },
    common::{
        compress_utils::decompress_bytes,
        dev_utils::{build_content_disposition, extract_uri_query_params, is_mime_image},
    },
};

static LOCAL_SHARE_DB: LazyLock<Mutex<HashMap<String, LocalShareEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct LocalShareEntry {
    data: ShareFileUploadData,
    /// `None` is kept forever (`always`); everything else has a deadline.
    expires_at: Option<Instant>,
    /// Whether the uploader checked "Allow download and remove" on /share.
    remove_on_download: bool,
}

impl LocalShareEntry {
    fn is_expired(&self) -> bool {
        self.expires_at.is_some_and(|expires_at| expires_at <= Instant::now())
    }
}

fn expires_at_from_retention(retention: &str) -> Option<Instant> {
    retention_days(retention).map(|days| Instant::now() + Duration::from_secs(days as u64 * 86_400))
}

/// Drops expired entries; the map is small, so a linear sweep on every access is enough
/// and no background task is needed.
fn evict_expired(local_db: &mut HashMap<String, LocalShareEntry>) {
    local_db.retain(|_, entry| !entry.is_expired());
}

#[axum::debug_handler]
pub async fn share_local_file_upload(request: Request) -> Result<impl IntoResponse, AppError> {
    let uri = request.uri().clone();
    let params = extract_uri_query_params(&uri);
    let file_name = params.get("file_name").unwrap_or(&"unknown_file");

    let retention = params
        .get("retention")
        .map(|value| normalize_retention(value))
        .unwrap_or(DEFAULT_RETENTION);

    // The recipient may only remove the file when the uploader checked the matching
    // checkbox on /share; anything else stays false.
    let remove_on_download = params
        .get("remove_on_download")
        .and_then(|value| value.parse::<bool>().ok())
        .unwrap_or(false);

    let prepared_data = share_file_prepare_for_upload(request, file_name, i32::MAX).await?;

    let mut local_db = LOCAL_SHARE_DB.lock().expect("Failed lock local share db");
    evict_expired(&mut local_db);
    let external_id = prepared_data.external_id.to_owned();
    local_db.insert(
        external_id.to_owned(),
        LocalShareEntry {
            data: prepared_data,
            expires_at: expires_at_from_retention(retention),
            remove_on_download,
        },
    );

    Ok((external_id.to_owned()).into_response())
}

/// Reads one locally uploaded file's info. Shared by the `/share_local_file_info`
/// route and `share_file_info_ex`, so both answer with the same shape and errors.
pub fn share_local_file_info_data(external_id: &str) -> Result<ShareFileInfoDto, AppError> {
    let mut local_db = LOCAL_SHARE_DB.lock().expect("Failed lock local share db");
    evict_expired(&mut local_db);
    if let Some(entry) = local_db.get(external_id) {
        let data = &entry.data;
        let is_image = is_mime_image(&data.mime_type);
        Ok(ShareFileInfoDto::new(
            data.file_name.to_owned(),
            data.mime_type.to_owned(),
            is_image,
            data.file_data.len() as i32,
            entry.remove_on_download,
        ))
    } else {
        Err(AppError::NotFound(format!("Not found file id={}!", external_id)))
    }
}

#[axum::debug_handler]
pub async fn share_local_file_info(request: Request) -> Result<Json<ShareFileInfoDto>, AppError> {
    let params = extract_uri_query_params(request.uri());
    let external_id = params.get("id").unwrap_or(&"");

    Ok(Json(share_local_file_info_data(external_id)?))
}

#[axum::debug_handler]
pub async fn share_local_file_download(request: Request) -> Result<impl IntoResponse, AppError> {
    let params = extract_uri_query_params(request.uri());
    let external_id = params.get("id").unwrap_or(&"");
    let thumbnail = params.get("thumbnail").unwrap_or(&"false").parse::<bool>()?;
    let remove = params.get("remove").unwrap_or(&"false").parse::<bool>()?;

    let mut local_db = LOCAL_SHARE_DB.lock().expect("Failed lock local share db");
    evict_expired(&mut local_db);
    if let Some(entry) = local_db.get(external_id.to_owned()) {
        // Removal is only allowed when the uploader checked the matching checkbox;
        // a hand-built `remove=true` URL must not delete the file.
        if remove && !entry.remove_on_download {
            return Err(AppError::BadRequest(
                "This file is not allowed to be removed after download".to_owned(),
            ));
        }

        let data = &entry.data;
        if thumbnail {
            let mut headers = HeaderMap::new();
            headers.insert(header::CACHE_CONTROL, "public, max-age=3600".parse()?);

            if let Some(image_thumbnail) = &data.image_thumbnail {
                headers.insert(header::CONTENT_TYPE, MIME_IMAGE_JPG.parse()?);
                Ok((headers, image_thumbnail.clone()).into_response())
            } else {
                headers.insert(header::CONTENT_TYPE, DEFAULT_CONTENT_TYPE.parse()?);
                Ok((headers, vec![]).into_response())
            }
        } else {
            let mut mime_type = data.mime_type.to_owned();
            if mime_type.is_empty() {
                mime_type = DEFAULT_CONTENT_TYPE.to_owned();
            }

            let mut file_data = data.file_data.clone();
            if !is_mime_image(&mime_type) {
                file_data = decompress_bytes(file_data)?;
            }

            let mut headers = HeaderMap::new();
            headers.insert(header::CACHE_CONTROL, "public, max-age=3600".parse()?);
            headers.insert(header::CONTENT_TYPE, mime_type.parse()?);
            headers
                .insert(header::CONTENT_DISPOSITION, build_content_disposition(&data.file_name)?);

            if remove {
                local_db.remove(external_id.to_owned());
            }

            Ok((headers, file_data).into_response())
        }
    } else {
        Err(AppError::NotFound(format!("Not found file id={}!", external_id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn always_and_none_never_expire() {
        assert!(expires_at_from_retention("always").is_none());
        assert!(expires_at_from_retention("none").is_none());
    }

    #[test]
    fn day_retentions_expire_in_the_future() {
        for retention in ["1d", "3d", "7d"] {
            let expires_at = expires_at_from_retention(retention).expect("has deadline");
            assert!(expires_at > Instant::now());
        }
    }

    #[test]
    fn expired_entries_are_detected() {
        let entry = LocalShareEntry {
            data: ShareFileUploadData {
                file_data: vec![],
                image_thumbnail: None,
                mime_type: String::new(),
                external_id: String::new(),
                file_name: String::new(),
            },
            expires_at: Some(Instant::now() - Duration::from_secs(1)),
            remove_on_download: false,
        };
        assert!(entry.is_expired());

        let entry =
            LocalShareEntry { expires_at: Some(Instant::now() + Duration::from_secs(60)), ..entry };
        assert!(!entry.is_expired());

        let entry = LocalShareEntry { expires_at: None, ..entry };
        assert!(!entry.is_expired());
    }

    #[test]
    fn evict_drops_only_expired() {
        let mut local_db = HashMap::new();
        let make = |expires_at| LocalShareEntry {
            data: ShareFileUploadData {
                file_data: vec![],
                image_thumbnail: None,
                mime_type: String::new(),
                external_id: String::new(),
                file_name: String::new(),
            },
            expires_at,
            remove_on_download: false,
        };
        local_db.insert("old".to_owned(), make(Some(Instant::now() - Duration::from_secs(1))));
        local_db.insert("fresh".to_owned(), make(Some(Instant::now() + Duration::from_secs(60))));
        local_db.insert("forever".to_owned(), make(None));

        evict_expired(&mut local_db);

        assert!(!local_db.contains_key("old"));
        assert!(local_db.contains_key("fresh"));
        assert!(local_db.contains_key("forever"));
    }
}
