use std::str::FromStr;

use getset::{CopyGetters, Getters, Setters};
use leptos::prelude::{
    Effect, Get, GetUntracked, ReadSignal, ReadUntracked, RwSignal, Set, WriteSignal,
};
use serde::{Deserialize, Serialize};

use crate::domain::rest_client::{
    model::{
        request_body_form::RequestBodyFormValues,
        request_body_kind::RequestBodyKind,
        request_body_multipart::{
            MultipartBodyError, RequestBodyMultipartValues, RequestFileRows, encode_multipart_body,
        },
        request_header::RequestHeaders,
        rest_client_context::RestClientContext,
    },
    util::request_store::{RequestFieldKind, get_stored_value, set_stored_value},
};

#[derive(Clone, Serialize, Deserialize, Getters, CopyGetters, Setters)]
pub struct RestClientProject {
    #[getset(get_copy = "pub")]
    id: i32,
    #[getset(get = "pub", set = "pub")]
    name: String,
}

impl RestClientProject {
    pub fn new(id: i32, name: String) -> Self {
        Self { id, name }
    }

    pub fn id_str(&self) -> String {
        self.id.to_string()
    }
}

#[derive(Clone, Debug)]
pub struct RequestBodyWire {
    pub body: Vec<u8>,
    /// Content type that comes from the body itself (multipart boundary). When it is
    /// `Some`, `body` is binary; otherwise it came from a `String`.
    pub content_type: Option<String>,
}

/// Why the body could not be assembled; the `Form` tab can hold a file part whose
/// bytes are gone after a reload, and the UI localizes that message.
#[derive(Clone, Debug)]
pub enum RequestBodyWireError {
    FileNotLoaded(String),
    FormEncode(serde_urlencoded::ser::Error),
}

#[derive(Clone, Debug)]
pub struct RequestParams {
    url: RwSignal<String>,
    method: RwSignal<String>,
    params_tab_selected: RwSignal<usize>,
    body: RwSignal<String>,
    body_type: RwSignal<RequestBodyKind>,
    body_formencoded: RwSignal<RequestBodyFormValues>,
    body_multipart: RwSignal<RequestBodyMultipartValues>,
    multipart_files: RwSignal<RequestFileRows>,
    multipart_tab: RwSignal<usize>,
    headers: RwSignal<RequestHeaders>,
    save_response: RwSignal<bool>,
}

impl RequestParams {
    pub fn new(rc_context: RestClientContext) -> Self {
        Self {
            url: create_signal("".to_owned(), RequestFieldKind::Url, rc_context.clone()),
            method: create_signal("".to_owned(), RequestFieldKind::Method, rc_context.clone()),
            params_tab_selected: create_signal(0, RequestFieldKind::ParamsTab, rc_context.clone()),
            body: create_signal("".to_owned(), RequestFieldKind::Body, rc_context.clone()),
            body_type: create_signal(
                RequestBodyKind::Text,
                RequestFieldKind::BodyType,
                rc_context.clone(),
            ),
            save_response: create_signal(false, RequestFieldKind::SaveResponse, rc_context.clone()),
            body_formencoded: create_signal(
                RequestBodyFormValues::new(),
                RequestFieldKind::BodyFormencoded,
                rc_context.clone(),
            ),
            body_multipart: create_signal(
                RequestBodyMultipartValues::new(),
                RequestFieldKind::BodyMultipart,
                rc_context.clone(),
            ),
            multipart_files: create_signal(
                RequestFileRows::new(),
                RequestFieldKind::MultipartFiles,
                rc_context.clone(),
            ),
            multipart_tab: create_signal(0, RequestFieldKind::MultipartTab, rc_context.clone()),
            headers: create_signal(
                RequestHeaders::new(),
                RequestFieldKind::Headers,
                rc_context.clone(),
            ),
        }
    }

    #[inline]
    pub fn url(&self) -> ReadSignal<String> {
        self.url.read_only()
    }

    #[inline]
    pub fn set_url(&self) -> WriteSignal<String> {
        self.url.write_only()
    }

    #[inline]
    pub fn method(&self) -> ReadSignal<String> {
        self.method.read_only()
    }

    #[inline]
    pub fn set_method(&self) -> WriteSignal<String> {
        self.method.write_only()
    }

    #[inline]
    pub fn body_type(&self) -> ReadSignal<RequestBodyKind> {
        self.body_type.read_only()
    }

    #[inline]
    pub fn set_body_type(&self) -> WriteSignal<RequestBodyKind> {
        self.body_type.write_only()
    }

    #[inline]
    pub fn body(&self) -> ReadSignal<String> {
        self.body.read_only()
    }

    #[inline]
    pub fn set_body(&self) -> WriteSignal<String> {
        self.body.write_only()
    }

    #[inline]
    pub fn save_response(&self) -> ReadSignal<bool> {
        self.save_response.read_only()
    }

    #[inline]
    pub fn set_save_response(&self) -> WriteSignal<bool> {
        self.save_response.write_only()
    }

    #[inline]
    pub fn params_tab_selected(&self) -> ReadSignal<usize> {
        self.params_tab_selected.read_only()
    }

    #[inline]
    pub fn set_params_tab_selected(&self) -> WriteSignal<usize> {
        self.params_tab_selected.write_only()
    }

    #[inline]
    pub fn body_formencoded(&self) -> ReadSignal<RequestBodyFormValues> {
        self.body_formencoded.read_only()
    }

    #[inline]
    pub fn set_body_formencoded(&self) -> WriteSignal<RequestBodyFormValues> {
        self.body_formencoded.write_only()
    }

    #[inline]
    pub fn body_multipart(&self) -> ReadSignal<RequestBodyMultipartValues> {
        self.body_multipart.read_only()
    }

    #[inline]
    pub fn set_body_multipart(&self) -> WriteSignal<RequestBodyMultipartValues> {
        self.body_multipart.write_only()
    }

    #[inline]
    pub fn multipart_files(&self) -> ReadSignal<RequestFileRows> {
        self.multipart_files.read_only()
    }

    #[inline]
    pub fn set_multipart_files(&self) -> WriteSignal<RequestFileRows> {
        self.multipart_files.write_only()
    }

    #[inline]
    pub fn multipart_tab(&self) -> ReadSignal<usize> {
        self.multipart_tab.read_only()
    }

    #[inline]
    pub fn set_multipart_tab(&self) -> WriteSignal<usize> {
        self.multipart_tab.write_only()
    }

    #[inline]
    pub fn headers(&self) -> ReadSignal<RequestHeaders> {
        self.headers.read_only()
    }

    #[inline]
    pub fn set_headers(&self) -> WriteSignal<RequestHeaders> {
        self.headers.write_only()
    }

    pub fn read_from_store(&self, rc_context: RestClientContext, request_id: i32) {
        self.headers
            .set(RequestHeaders::read_from_store(&rc_context.project.read_untracked(), request_id));

        self.params_tab_selected.set(
            get_stored_value(
                RequestFieldKind::ParamsTab,
                "0".to_owned(),
                &rc_context.project.read_untracked(),
                rc_context.request.read_untracked().id(),
            )
            .parse()
            .unwrap_or(0),
        );

        self.body_formencoded.set(RequestBodyFormValues::read_from_store(
            &rc_context.project.read_untracked(),
            request_id,
        ));
        self.body_multipart.set(RequestBodyMultipartValues::read_from_store(
            &rc_context.project.read_untracked(),
            request_id,
        ));
        self.multipart_files.set(RequestFileRows::read_from_store(
            &rc_context.project.read_untracked(),
            request_id,
        ));
        self.multipart_tab.set(
            get_stored_value(
                RequestFieldKind::MultipartTab,
                "0".to_owned(),
                &rc_context.project.read_untracked(),
                request_id,
            )
            .parse()
            .unwrap_or(0)
            // The `Form` tab only has Fields and Files; a stale value must not hide both.
            .min(1),
        );
        self.body.set(get_stored_value(
            RequestFieldKind::Body,
            "".to_owned(),
            rc_context.project.read_untracked().as_str(),
            request_id,
        ));
        self.body_type.set(
            RequestBodyKind::from_str(&get_stored_value(
                RequestFieldKind::BodyType,
                "".to_owned(),
                rc_context.project.read_untracked().as_str(),
                request_id,
            ))
            .unwrap_or_default(),
        );

        self.save_response.set(
            get_stored_value(
                RequestFieldKind::SaveResponse,
                "false".to_owned(),
                rc_context.project.read_untracked().as_str(),
                rc_context.request.read_untracked().id(),
            )
            .parse::<bool>()
            .unwrap_or_default(),
        );
    }

    pub fn get_body(&self) -> Result<String, serde_urlencoded::ser::Error> {
        Ok(match self.body_type.get_untracked() {
            RequestBodyKind::Formencoded => {
                self.body_formencoded.get_untracked().to_urlencoded_string()?
            }
            RequestBodyKind::Text | RequestBodyKind::Json | RequestBodyKind::Xml => {
                self.body.get_untracked()
            }
            // A multipart body is binary, so the text getter never sees it; it is
            // assembled through `get_body_wire`.
            RequestBodyKind::Multipart => String::new(),
        })
    }

    /// Body that goes on the wire together with a content type the body itself
    /// dictates. A multipart body always picks its own boundary, so a hand-typed
    /// `Content-Type` must not win over it.
    pub fn get_body_wire(&self) -> Result<RequestBodyWire, RequestBodyWireError> {
        if self.body_type.get_untracked() == RequestBodyKind::Multipart {
            let multipart = encode_multipart_body(
                &self.body_multipart.get_untracked(),
                &self.multipart_files.get_untracked(),
            )
            .map_err(|err| match err {
                MultipartBodyError::FileNotLoaded(name) => {
                    RequestBodyWireError::FileNotLoaded(name)
                }
            })?;

            return Ok(RequestBodyWire {
                body: multipart.bytes,
                content_type: Some(multipart.content_type),
            });
        }

        let body = self.get_body().map_err(RequestBodyWireError::FormEncode)?;
        Ok(RequestBodyWire { body: body.into_bytes(), content_type: None })
    }
}

fn create_signal<T>(value: T, field: RequestFieldKind, rc_context: RestClientContext) -> RwSignal<T>
where
    T: ToString + Clone + Send + Sync + 'static,
{
    let signal = RwSignal::new(value);

    Effect::watch(
        move || signal.get(),
        move |value, _prev, _| {
            set_stored_value(
                rc_context.project.read_only(),
                rc_context.request.read_untracked().id(),
                field,
                &value.to_string(),
            )
        },
        false,
    );

    signal
}

impl RequestParams {
    pub fn content_type(&self) -> Option<String> {
        self.headers
            .read_untracked()
            .iter()
            .find(|h| h.name().read_untracked().as_str().to_lowercase() == "content-type")
            .map(|h| h.value().get_untracked())
    }
}
