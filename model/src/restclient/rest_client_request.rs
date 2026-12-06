use std::collections::HashMap;

use base64::{Engine, engine::general_purpose::STANDARD};
use getset::{Getters, WithSetters};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default, Getters, WithSetters)]
#[get = "pub"]
#[set_with = "pub"]
pub struct RestClientRequest {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: String,
    /// The body is binary (`multipart/form-data`) and travels base64-encoded, because
    /// the request DTO crosses the HTTP boundary as JSON.
    #[serde(default)]
    body_base64: bool,
    /// Plain variable values, keyed by lowercase name. The page reads them from its
    /// own store and the server expands them in the same single pass as the secure
    /// ones, so a value can never be expanded twice.
    #[serde(default)]
    vars: HashMap<String, String>,
}

impl RestClientRequest {
    /// Body as the bytes that go on the wire.
    pub fn body_bytes(&self) -> Result<Vec<u8>, base64::DecodeError> {
        if self.body_base64 {
            STANDARD.decode(self.body.as_bytes())
        } else {
            Ok(self.body.as_bytes().to_vec())
        }
    }

    /// Sets a binary body; it is stored base64-encoded and flagged as such.
    pub fn with_binary_body(self, bytes: &[u8]) -> Self {
        Self { body: STANDARD.encode(bytes), body_base64: true, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> RestClientRequest {
        RestClientRequest {
            method: "POST".to_owned(),
            url: "http://example.com".to_owned(),
            headers: vec![],
            body: String::new(),
            body_base64: false,
            vars: HashMap::new(),
        }
    }

    #[test]
    fn plain_body_passes_through() {
        let request = RestClientRequest { body: "hello".to_owned(), ..request() };
        assert_eq!(request.body_bytes().unwrap(), b"hello");
        assert!(!request.body_base64());
    }

    #[test]
    fn binary_body_roundtrips() {
        let original: Vec<u8> = (0..=255u8).collect();
        let request = request().with_binary_body(&original);
        assert!(request.body_base64());
        // Stored encoded, so the JSON boundary stays text-safe.
        assert!(!request.body().as_bytes().contains(&b'\0'));
        assert_eq!(request.body_bytes().unwrap(), original);
    }

    #[test]
    fn invalid_base64_is_an_error() {
        let request = RestClientRequest {
            body: "not base64 !!!".to_owned(),
            body_base64: true,
            ..request()
        };
        assert!(request.body_bytes().is_err());
    }

    #[test]
    fn serde_defaults_cover_optional_fields() {
        // Older clients send no `body_base64`/`vars`; deserialization must not fail.
        let json = r#"{"method":"GET","url":"http://x","headers":[],"body":""}"#;
        let request: RestClientRequest = serde_json::from_str(json).unwrap();
        assert!(!request.body_base64());
        assert!(request.vars().is_empty());
        assert_eq!(request.body_bytes().unwrap(), Vec::<u8>::new());
    }
}
