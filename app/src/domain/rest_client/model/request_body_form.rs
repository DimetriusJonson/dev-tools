use std::{
    fmt::Display,
    slice::{Iter, IterMut},
};

use leptos::{
    leptos_dom::logging::console_log,
    prelude::{GetUntracked, ReadSignal, RwSignal, WriteSignal},
};
use uuid::Uuid;

use crate::{
    components::layout::property_editor::KeyValueTableItem,
    domain::rest_client::util::request_store::{RequestFieldKind, get_stored_value},
};

type KeyValueVector = Vec<(String, String)>;

/// `application/x-www-form-urlencoded` of `rows`, in table order and with duplicates
/// kept, like the reference's `URLSearchParams`: a space becomes `+` and only
/// alphanumerics and `*-._` stay as they are. A row without a name is dropped.
pub fn encode_form_rows(rows: &[(String, String)]) -> String {
    let mut encoded = String::new();

    for (name, value) in rows {
        if name.trim().is_empty() {
            continue;
        }
        if !encoded.is_empty() {
            encoded.push('&');
        }
        encoded.push_str(&encode_form_component(name));
        encoded.push('=');
        encoded.push_str(&encode_form_component(value));
    }

    encoded
}

fn encode_form_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());

    for byte in value.as_bytes() {
        match byte {
            b' ' => encoded.push('+'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                encoded.push(*byte as char);
            }
            _ => encoded.push_str(&format!("%{:02X}", byte)),
        }
    }

    encoded
}

#[derive(Clone, Debug)]
pub struct RequestBodyFormValue {
    id: String,
    name: RwSignal<String>,
    value: RwSignal<String>,
}

impl RequestBodyFormValue {
    pub fn id(&self) -> &String {
        &self.id
    }

    #[inline]
    pub fn name(&self) -> ReadSignal<String> {
        self.name.read_only()
    }

    #[inline]
    pub fn set_name(&self) -> WriteSignal<String> {
        self.name.write_only()
    }

    #[inline]
    pub fn set_value(&self) -> WriteSignal<String> {
        self.value.write_only()
    }
}

#[derive(Clone, Debug)]
pub struct RequestBodyFormValues {
    inner: Vec<RequestBodyFormValue>,
}

impl RequestBodyFormValues {
    pub fn new() -> Self {
        Self { inner: Vec::new() }
    }

    #[inline]
    pub fn push(&mut self, header: RequestBodyFormValue) {
        self.inner.push(header)
    }

    #[inline]
    pub fn iter(&self) -> Iter<'_, RequestBodyFormValue> {
        self.inner.iter()
    }

    #[inline]
    pub fn iter_mut(&mut self) -> IterMut<'_, RequestBodyFormValue> {
        self.inner.iter_mut()
    }

    #[inline]
    pub fn remove_by_id(&mut self, id: String) {
        self.inner.retain(|h| h.id != id);
    }

    #[inline]
    pub fn vec_owned(&self) -> Vec<RequestBodyFormValue> {
        self.inner.clone()
    }

    pub fn read_from_store(project_id: &str, request_id: i32) -> RequestBodyFormValues {
        let stored_value = get_stored_value(
            RequestFieldKind::BodyFormencoded,
            "".to_owned(),
            project_id,
            request_id,
        );
        if stored_value.is_empty() {
            return RequestBodyFormValues::new();
        }

        let mut result = RequestBodyFormValues::new();
        match serde_json::from_str::<KeyValueVector>(&stored_value) {
            Ok(values) => {
                for value in values.iter() {
                    result.push(RequestBodyFormValue::new(value.0.to_owned(), value.1.to_owned()));
                }
            }
            Err(err) => console_log(&format!("Error: {}", err)),
        }
        result
    }

    /// The body of the `Form-encode` tab, encoded the way the reference does it with
    /// `URLSearchParams`: table order, duplicates kept, a space as `+`.
    pub fn to_urlencoded_string(&self) -> Result<String, serde_urlencoded::ser::Error> {
        let rows: Vec<(String, String)> =
            self.iter().map(|fv| (fv.name.get_untracked(), fv.value.get_untracked())).collect();

        Ok(encode_form_rows(&rows))
    }

    pub fn to_json(&self) -> Result<String, String> {
        let list: KeyValueVector =
            self.iter().map(|h| (h.name.get_untracked(), h.value.get_untracked())).collect();

        serde_json::to_string(&list).map_err(|err| err.to_string())
    }
}

impl Display for RequestBodyFormValues {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.to_json() {
            Ok(json) => write!(f, "{}", json),
            Err(err) => write!(f, "Parse json error: {}", err),
        }
    }
}

impl RequestBodyFormValue {
    pub fn new(name: String, value: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            name: RwSignal::new(name),
            value: RwSignal::new(value),
        }
    }
}

impl KeyValueTableItem for RequestBodyFormValue {
    #[inline]
    fn id(&self) -> String {
        self.id.to_string()
    }

    #[inline]
    fn name(&self) -> ReadSignal<String> {
        self.name.read_only()
    }

    #[inline]
    fn set_name(&self) -> WriteSignal<String> {
        self.name.write_only()
    }

    #[inline]
    fn value(&self) -> ReadSignal<String> {
        self.value.read_only()
    }

    #[inline]
    fn set_value(&self) -> WriteSignal<String> {
        self.value.write_only()
    }
}
