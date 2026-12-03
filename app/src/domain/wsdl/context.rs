use std::collections::HashMap;

use leptos::prelude::*;

use crate::domain::wsdl::SOAP_VERSION_11;
use crate::domain::wsdl::types::{
    HeaderItem, HeaderRow, WsdlFileSummary, WsdlOperationDetail, WsdlProject,
};
use crate::domain::wsdl::util::{
    locked_headers, merge_locked_headers, select_endpoint, version_of,
};

/// The XML/Headers/Raw tabs of the request panel.
pub const REQUEST_TAB_XML: usize = 0;
pub const REQUEST_TAB_HEADERS: usize = 1;
pub const REQUEST_TAB_RAW: usize = 2;

/// The XML/Headers/Raw tabs of the response panel.
pub const RESPONSE_TAB_XML: usize = 0;
pub const RESPONSE_TAB_HEADERS: usize = 1;
pub const RESPONSE_TAB_RAW: usize = 2;

/// A re-import the user has to confirm because it would throw away edited templates.
#[derive(Clone, PartialEq)]
pub struct PendingOverwrite {
    pub file_id: String,
    pub url: String,
}

/// Why a stopped download or call ended. `Running` means nobody asked to stop it, so a
/// failure is reported as the browser's own error.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum StopReason {
    #[default]
    Running,
    Timeout,
    Cancelled,
}

/// Everything the WSDL page shares between its panels.
#[derive(Clone, Copy)]
pub struct WsdlContext {
    pub projects: RwSignal<Vec<WsdlProject>>,
    pub files: RwSignal<Vec<WsdlFileSummary>>,
    pub project_id: RwSignal<String>,
    pub operation_id: RwSignal<String>,
    pub filter: RwSignal<String>,
    /// The branches the user opened or closed by hand: the value is the state the click
    /// left, so a click can fold the branch the selected operation opened itself.
    pub expanded: RwSignal<HashMap<String, bool>>,

    pub detail: RwSignal<Option<WsdlOperationDetail>>,
    pub detail_token: RwSignal<u32>,
    /// The file menu asked for a call before the row of the operation was read: the
    /// loaded detail triggers it, so the envelope is built from the document.
    pub pending_execute: RwSignal<bool>,
    pub running: RwSignal<bool>,
    pub xml_body: RwSignal<String>,
    pub user_headers: RwSignal<Vec<HeaderItem>>,
    pub endpoint_id: RwSignal<String>,
    pub req_tab: RwSignal<usize>,
    pub res_tab: RwSignal<usize>,

    pub response_body: RwSignal<String>,
    pub response_headers: RwSignal<Vec<HeaderRow>>,
    pub response_status_line: RwSignal<String>,
    pub response_status_code: RwSignal<u16>,
    pub response_size: RwSignal<Option<u64>>,
    pub response_time: RwSignal<u64>,
    pub save_response: RwSignal<bool>,

    pub pending_overwrite: RwSignal<Option<PendingOverwrite>>,
    pub pending_reset: RwSignal<bool>,
    pub deleting_file: RwSignal<String>,
    pub show_help: RwSignal<bool>,
    pub importing: RwSignal<bool>,

    /// The request in flight: its cancel token (`0` when nothing runs) and why it was
    /// stopped, which tells a cancellation apart from a failure nobody caused.
    pub abort: RwSignal<u32>,
    pub stop_reason: RwSignal<StopReason>,
}

impl WsdlContext {
    pub fn new() -> Self {
        Self {
            projects: RwSignal::new(Vec::new()),
            files: RwSignal::new(Vec::new()),
            project_id: RwSignal::new(String::new()),
            operation_id: RwSignal::new(String::new()),
            filter: RwSignal::new(String::new()),
            expanded: RwSignal::new(HashMap::new()),

            detail: RwSignal::new(None),
            detail_token: RwSignal::new(0),
            pending_execute: RwSignal::new(false),
            running: RwSignal::new(false),
            xml_body: RwSignal::new(String::new()),
            user_headers: RwSignal::new(Vec::new()),
            endpoint_id: RwSignal::new(String::new()),
            req_tab: RwSignal::new(REQUEST_TAB_XML),
            res_tab: RwSignal::new(RESPONSE_TAB_XML),

            response_body: RwSignal::new(String::new()),
            response_headers: RwSignal::new(Vec::new()),
            response_status_line: RwSignal::new(String::new()),
            response_status_code: RwSignal::new(0),
            response_size: RwSignal::new(None),
            response_time: RwSignal::new(0),
            save_response: RwSignal::new(false),

            pending_overwrite: RwSignal::new(None),
            pending_reset: RwSignal::new(false),
            deleting_file: RwSignal::new(String::new()),
            show_help: RwSignal::new(false),
            importing: RwSignal::new(false),

            abort: RwSignal::new(0),
            stop_reason: RwSignal::new(StopReason::Running),
        }
    }

    /// Address the call goes to: the endpoint picked by hand, else the first one.
    /// The reads are tracked: a button gated on the address has to learn that an
    /// operation with one was opened, and an untracked read keeps the answer of the
    /// first render forever.
    pub fn endpoint_url(&self) -> String {
        let endpoint_id = self.endpoint_id.get();
        let detail = self.detail.get();

        match &detail {
            Some(detail) => select_endpoint(&detail.endpoints, &endpoint_id)
                .map(|endpoint| endpoint.url.clone())
                .unwrap_or_default(),
            None => String::new(),
        }
    }

    /// The rows a binding writes on its own for the endpoint now selected, tracked for
    /// the same reason as the address: they change with the operation and the endpoint.
    pub fn locked_rows(&self) -> Vec<HeaderRow> {
        let detail = self.detail.get();
        let endpoint_id = self.endpoint_id.get();

        match &detail {
            Some(detail) => {
                let version = version_of(&detail.endpoints, &endpoint_id);
                locked_headers(&version, &detail.soap_action)
            }
            None => locked_headers(SOAP_VERSION_11, ""),
        }
    }

    /// Rows the request actually sends: the locked ones rebuilt from the endpoint, then the user's.
    pub fn merged_headers(&self) -> Vec<HeaderRow> {
        let user_rows = self.user_headers.get().iter().map(HeaderItem::row).collect::<Vec<_>>();
        merge_locked_headers(&self.locked_rows(), &user_rows)
    }
}

impl Default for WsdlContext {
    fn default() -> Self {
        Self::new()
    }
}
