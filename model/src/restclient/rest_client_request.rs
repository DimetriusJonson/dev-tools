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
