use crate::db::DbPool;
use sqlx::prelude::FromRow;

#[derive(FromRow)]
pub struct ShareFile {
    pub file_name: String,
    pub file_data: Vec<u8>,
    pub mime_type: String,
    pub remove_on_download: bool,
}

#[derive(FromRow)]
pub struct ShareFileInfo {
    pub file_name: String,
    pub mime_type: String,
    pub file_size: i32,
    pub remove_on_download: bool,
}

pub async fn create_share_file_in_db(
    external_id: &str,
    file_name: &str,
    content_type: &str,
    file_data: Vec<u8>,
    image_thumbnail: Option<Vec<u8>>,
    retention_days: Option<i32>,
    remove_on_download: bool,
    pool: &DbPool,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"
            INSERT INTO share_files (external_id, file_name, mime_type, file_data, image_thumbnail, expires_at, remove_on_download) 
            VALUES ($1, $2, $3, $4, $5, CASE WHEN $6::int IS NULL THEN NULL ELSE now() + make_interval(days => $6::int) END, $7)
            RETURNING id
        "#,
    )
    .bind(external_id)
    .bind(file_name)
    .bind(content_type)
    .bind(file_data)
    .bind(image_thumbnail)
    .bind(retention_days)
    .bind(remove_on_download)
    .fetch_one(pool)
    .await
}

pub async fn delete_old_share_files_in_db(pool: &DbPool) -> Result<(), sqlx::Error> {
    sqlx::query("delete from share_files where expires_at is not null and expires_at < now()")
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_share_file_thumbnail_from_db(
    external_id: &str,
    pool: &DbPool,
) -> Result<Option<Vec<u8>>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT image_thumbnail FROM share_files WHERE external_id=$1 AND (expires_at IS NULL OR expires_at > now())",
    )
    .bind(external_id)
    .fetch_optional(pool)
    .await
}

pub async fn get_share_file_from_db(
    external_id: &str,
    pool: &DbPool,
) -> Result<Option<ShareFile>, sqlx::Error> {
    // Expired rows are treated as missing so a link never outlives its retention,
    // and a missing id must not surface as a 500 from `fetch_one`'s RowNotFound.
    sqlx::query_as::<_, ShareFile>(
        "SELECT file_name, mime_type, file_data, remove_on_download FROM share_files WHERE external_id=$1 AND (expires_at IS NULL OR expires_at > now())",
    )
    .bind(external_id)
    .fetch_optional(pool)
    .await
}

pub async fn get_share_file_info_from_db(
    external_id: &str,
    pool: &DbPool,
) -> Result<Option<ShareFileInfo>, sqlx::Error> {
    sqlx::query_as::<_, ShareFileInfo>(
        "SELECT file_name, mime_type, length(file_data) as file_size, remove_on_download FROM share_files WHERE external_id=$1 AND (expires_at IS NULL OR expires_at > now())",
    )
    .bind(external_id)
    .fetch_optional(pool)
    .await
}

pub async fn delete_share_file_from_db(
    external_id: &str,
    pool: &DbPool,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM share_files WHERE external_id=$1")
        .bind(external_id)
        .execute(pool)
        .await?;
    Ok(())
}
