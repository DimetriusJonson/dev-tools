use std::{
    fmt::Display,
    slice::{Iter, IterMut},
};

use leptos::prelude::{GetUntracked, ReadSignal, ReadUntracked, RwSignal, Set, WriteSignal};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    components::layout::property_editor::KeyValueTableItem,
    domain::rest_client::util::request_store::{RequestFieldKind, get_stored_value},
};

/// Body of a `multipart/form-data` request, already encoded into bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultipartBody {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

/// Why the `Form` tab could not be encoded. The message is built by the UI so it can
/// be localized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MultipartBodyError {
    /// The row kept its name after a reload, but the picked bytes are gone: the
    /// browser build only keeps a file in memory for the current session.
    FileNotLoaded(String),
}

#[derive(Clone, Debug)]
pub struct RequestBodyMultipartValue {
    id: String,
    name: RwSignal<String>,
    value: RwSignal<String>,
}

impl RequestBodyMultipartValue {
    pub fn new(name: String, value: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: RwSignal::new(name),
            value: RwSignal::new(value),
        }
    }

    pub fn id(&self) -> &String {
        &self.id
    }

    pub fn set_name(&self) -> WriteSignal<String> {
        self.name.write_only()
    }

    pub fn set_value(&self) -> WriteSignal<String> {
        self.value.write_only()
    }
}

impl KeyValueTableItem for RequestBodyMultipartValue {
    fn id(&self) -> String {
        self.id.to_string()
    }

    fn name(&self) -> ReadSignal<String> {
        self.name.read_only()
    }

    fn set_name(&self) -> WriteSignal<String> {
        self.name.write_only()
    }

    fn value(&self) -> ReadSignal<String> {
        self.value.read_only()
    }

    fn set_value(&self) -> WriteSignal<String> {
        self.value.write_only()
    }
}

/// Plain fields of the `Form` tab; the file parts live in [`RequestFileRows`].
#[derive(Clone, Debug)]
pub struct RequestBodyMultipartValues {
    inner: Vec<RequestBodyMultipartValue>,
}

impl RequestBodyMultipartValues {
    pub fn new() -> Self {
        Self { inner: Vec::new() }
    }

    pub fn push(&mut self, value: RequestBodyMultipartValue) {
        self.inner.push(value)
    }

    pub fn iter(&self) -> Iter<'_, RequestBodyMultipartValue> {
        self.inner.iter()
    }

    pub fn iter_mut(&mut self) -> IterMut<'_, RequestBodyMultipartValue> {
        self.inner.iter_mut()
    }

    pub fn remove_by_id(&mut self, id: String) {
        self.inner.retain(|v| v.id != id);
    }

    pub fn vec_owned(&self) -> Vec<RequestBodyMultipartValue> {
        self.inner.clone()
    }

    pub fn read_from_store(project_id: &str, request_id: i32) -> RequestBodyMultipartValues {
        let stored_value = get_stored_value(
            RequestFieldKind::BodyMultipart,
            "".to_owned(),
            project_id,
            request_id,
        );
        if stored_value.is_empty() {
            return RequestBodyMultipartValues::new();
        }

        let mut result = RequestBodyMultipartValues::new();
        if let Ok(values) = serde_json::from_str::<Vec<(String, String)>>(&stored_value) {
            for value in values.iter() {
                result.push(RequestBodyMultipartValue::new(value.0.to_owned(), value.1.to_owned()));
            }
        }
        result
    }

    pub fn to_json(&self) -> Result<String, String> {
        let list: Vec<(String, String)> =
            self.iter().map(|v| (v.name.get_untracked(), v.value.get_untracked())).collect();

        serde_json::to_string(&list).map_err(|err| err.to_string())
    }
}

impl Display for RequestBodyMultipartValues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.to_json() {
            Ok(json) => write!(f, "{}", json),
            Err(err) => write!(f, "Parse json error: {}", err),
        }
    }
}

/// A file part of the `Form` tab. Only its name and filename are stored, so after a
/// reload the row is shown but has no bytes left to send.
#[derive(Clone, Debug)]
pub struct RequestFileRow {
    id: String,
    name: RwSignal<String>,
    filename: RwSignal<String>,
    /// Local path of an imported `-F name=@path` part. The browser cannot read a picked
    /// file's path, so a picked row leaves it empty and the cURL export falls back to
    /// the filename.
    path: RwSignal<String>,
    bytes: RwSignal<Vec<u8>>,
    loaded: RwSignal<bool>,
}

impl RequestFileRow {
    pub fn new(name: String, filename: String, bytes: Vec<u8>) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: RwSignal::new(name),
            filename: RwSignal::new(filename),
            path: RwSignal::new(String::new()),
            bytes: RwSignal::new(bytes),
            loaded: RwSignal::new(true),
        }
    }

    /// A row read back from the store: it kept its name, filename and imported path,
    /// but the picked bytes only ever live in memory, so it counts as not loaded.
    pub fn restored(name: String, filename: String, path: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: RwSignal::new(name),
            filename: RwSignal::new(filename),
            path: RwSignal::new(path),
            bytes: RwSignal::new(Vec::new()),
            loaded: RwSignal::new(false),
        }
    }

    pub fn id(&self) -> &String {
        &self.id
    }

    pub fn name(&self) -> ReadSignal<String> {
        self.name.read_only()
    }

    pub fn set_name(&self) -> WriteSignal<String> {
        self.name.write_only()
    }

    pub fn filename(&self) -> ReadSignal<String> {
        self.filename.read_only()
    }

    pub fn set_filename(&self) -> WriteSignal<String> {
        self.filename.write_only()
    }

    pub fn path(&self) -> ReadSignal<String> {
        self.path.read_only()
    }

    pub fn set_bytes(&self) -> WriteSignal<Vec<u8>> {
        self.bytes.write_only()
    }

    /// Whether the picked bytes are still in memory; false after a reload.
    pub fn loaded(&self) -> ReadSignal<bool> {
        self.loaded.read_only()
    }

    /// Replaces the picked file of this row; the caller writes through the outer
    /// collection so the row is stored again. A freshly picked file replaces an imported
    /// path, because the new pick is what will be sent.
    pub fn set_file(&self, filename: String, bytes: Vec<u8>) {
        self.set_filename().set(filename);
        self.path.set(String::new());
        self.set_bytes().set(bytes);
        self.loaded.set(true);
    }
}

#[derive(Clone, Debug)]
pub struct RequestFileRows {
    inner: Vec<RequestFileRow>,
}

#[derive(Serialize, Deserialize)]
struct StoredFileRow {
    name: String,
    filename: String,
    /// Path of an imported file part; empty for a row picked in the browser.
    #[serde(default)]
    path: String,
}

/// JSON the store keeps for file rows, built from plain part-name, filename and path
/// triples; the cURL import has nothing else to keep.
pub fn stored_file_rows_json(rows: &[(String, String, String)]) -> Result<String, String> {
    let rows: Vec<StoredFileRow> = rows
        .iter()
        .map(|(name, filename, path)| StoredFileRow {
            name: name.to_owned(),
            filename: filename.to_owned(),
            path: path.to_owned(),
        })
        .collect();

    serde_json::to_string(&rows).map_err(|err| err.to_string())
}

impl RequestFileRows {
    pub fn new() -> Self {
        Self { inner: Vec::new() }
    }

    pub fn push(&mut self, row: RequestFileRow) {
        self.inner.push(row)
    }

    pub fn iter(&self) -> Iter<'_, RequestFileRow> {
        self.inner.iter()
    }

    pub fn iter_mut(&mut self) -> IterMut<'_, RequestFileRow> {
        self.inner.iter_mut()
    }

    pub fn remove_by_id(&mut self, id: String) {
        self.inner.retain(|r| r.id != id);
    }

    pub fn vec_owned(&self) -> Vec<RequestFileRow> {
        self.inner.clone()
    }

    pub fn read_from_store(project_id: &str, request_id: i32) -> RequestFileRows {
        let stored_value = get_stored_value(
            RequestFieldKind::MultipartFiles,
            "".to_owned(),
            project_id,
            request_id,
        );
        if stored_value.is_empty() {
            return RequestFileRows::new();
        }

        let mut result = RequestFileRows::new();
        if let Ok(rows) = serde_json::from_str::<Vec<StoredFileRow>>(&stored_value) {
            for row in rows {
                result.push(RequestFileRow::restored(row.name, row.filename, row.path));
            }
        }
        result
    }

    pub fn to_json(&self) -> Result<String, String> {
        let rows: Vec<StoredFileRow> = self
            .iter()
            .map(|row| StoredFileRow {
                name: row.name.get_untracked(),
                filename: row.filename.get_untracked(),
                path: row.path.get_untracked(),
            })
            .collect();

        serde_json::to_string(&rows).map_err(|err| err.to_string())
    }
}

impl Display for RequestFileRows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.to_json() {
            Ok(json) => write!(f, "{}", json),
            Err(err) => write!(f, "Parse json error: {}", err),
        }
    }
}

/// Encodes the `Form` tab into a `multipart/form-data` body, mirroring the Svelte
/// reference (`utils/http/multipart.ts`). Only rows with a part name are sent.
pub fn encode_multipart_body(
    values: &RequestBodyMultipartValues,
    files: &RequestFileRows,
) -> Result<MultipartBody, MultipartBodyError> {
    let boundary = Uuid::new_v4().to_string();
    let mut out: Vec<u8> = Vec::new();

    for field in values.iter() {
        let name = field.name.get_untracked();
        if name.trim().is_empty() {
            continue;
        }
        out.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        out.extend_from_slice(
            format!(
                "content-disposition: form-data; name=\"{}\"\r\n\r\n",
                sanitize_parameter(name.trim())
            )
            .as_bytes(),
        );
        out.extend_from_slice(field.value.get_untracked().as_bytes());
        out.extend_from_slice(b"\r\n");
    }

    for file in files.iter() {
        let name = file.name.get_untracked();
        if name.trim().is_empty() {
            continue;
        }
        if !file.loaded.get_untracked() {
            return Err(MultipartBodyError::FileNotLoaded(name.trim().to_owned()));
        }
        let bytes = file.bytes.read_untracked();
        let filename = file.filename.get_untracked();
        out.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        out.extend_from_slice(file_disposition(name.trim(), &filename).as_bytes());
        out.extend_from_slice(
            format!("\r\ncontent-type: {}\r\n\r\n", content_type_for_filename(&filename))
                .as_bytes(),
        );
        out.extend_from_slice(&bytes);
        out.extend_from_slice(b"\r\n");
    }

    out.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());

    Ok(MultipartBody {
        bytes: out,
        content_type: format!("multipart/form-data; boundary={}", boundary),
    })
}

fn sanitize_parameter(value: &str) -> String {
    value.replace(['"', '\\'], "_").replace(['\r', '\n'], " ")
}

fn file_disposition(part_name: &str, filename: &str) -> String {
    let mut parameters = vec![
        format!("name=\"{}\"", sanitize_parameter(part_name)),
        format!("filename=\"{}\"", sanitize_parameter(filename)),
    ];
    if needs_extended_filename(filename) {
        parameters.push(format!("filename*=UTF-8''{}", urlencoding::encode(filename)));
    }
    format!("content-disposition: form-data; {}\r\n", parameters.join("; "))
}

/// True when the filename needs RFC 5987 `filename*` to survive.
fn needs_extended_filename(filename: &str) -> bool {
    !filename.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                ' ' | '.'
                    | '!'
                    | '#'
                    | '$'
                    | '%'
                    | '&'
                    | '\''
                    | '*'
                    | '+'
                    | '-'
                    | '^'
                    | '_'
                    | '`'
                    | '|'
                    | '~'
                    | '@'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
            )
    })
}

/// Media type of a file part by extension; the browser has no OS media-type table.
fn content_type_for_filename(filename: &str) -> &'static str {
    let extension = filename
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase())
        .unwrap_or_default();

    match extension.as_str() {
        "txt" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "json" => "application/json",
        "yaml" | "yml" => "application/x-yaml",
        "toml" => "application/toml",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "tar" => "application/x-tar",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}
