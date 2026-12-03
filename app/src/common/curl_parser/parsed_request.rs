/// Kind of body the imported command carries. Body types live here rather than in the
/// rest client model so this parser stays independent of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CurlBodyType {
    #[default]
    Text,
    Json,
    Xml,
    Form,
    Multipart,
}

/// File part of a `-F name=@path` flag. The browser cannot read a local path, so only
/// the part name and the filename survive; the user picks the file again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurlFileRow {
    pub name: String,
    pub path: String,
    pub filename: String,
}

/// Result of [`parse_curl_cmd`](super::parser::parse_curl_cmd).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// Text body; empty for `Form` and `Form` multipart requests, whose rows live in
    /// `form` and `multipart`.
    pub body: String,
    pub body_type: CurlBodyType,
    pub form: Vec<(String, String)>,
    pub multipart: Vec<(String, String)>,
    pub files: Vec<CurlFileRow>,
}
