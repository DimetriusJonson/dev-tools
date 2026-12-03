use leptos::prelude::*;
use serde::{Deserialize, Serialize};

use crate::components::layout::property_editor::KeyValueTableItem;

/// One header row: the name and the value exactly as the user typed them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HeaderRow {
    pub name: String,
    pub value: String,
}

impl HeaderRow {
    pub fn new(name: &str, value: &str) -> Self {
        Self { name: name.to_owned(), value: value.to_owned() }
    }
}

/// The same row as the header table edits it: the two fields live in signals so the
/// table writes them in place, and the persisted `HeaderRow` is taken from them on save.
#[derive(Clone)]
pub struct HeaderItem {
    pub id: String,
    pub name: RwSignal<String>,
    pub value: RwSignal<String>,
}

impl HeaderItem {
    pub fn new(id: &str, name: &str, value: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: RwSignal::new(name.to_owned()),
            value: RwSignal::new(value.to_owned()),
        }
    }

    /// The row as it is stored and sent.
    pub fn row(&self) -> HeaderRow {
        HeaderRow::new(&self.name.get_untracked(), &self.value.get_untracked())
    }

    pub fn rows(items: &[HeaderItem]) -> Vec<HeaderRow> {
        items.iter().map(HeaderItem::row).collect()
    }

    /// Rows read from storage become table items; the id only keys the list.
    pub fn from_rows(rows: &[HeaderRow]) -> Vec<HeaderItem> {
        rows.iter()
            .enumerate()
            .map(|(index, row)| HeaderItem::new(&index.to_string(), &row.name, &row.value))
            .collect()
    }
}

impl KeyValueTableItem for HeaderItem {
    fn id(&self) -> String {
        self.id.clone()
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

/// A project groups imported WSDL files; the explorer also offers a no-project view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WsdlProject {
    pub id: String,
    pub name: String,
    pub created_at: String,
    /// The position in the order the explorer lists projects.
    pub sort_order: i64,
}

/// One port of a service: the address a SOAP call is sent to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WsdlEndpoint {
    pub id: String,
    pub url: String,
    pub soap_version: String,
    pub soap_action: String,
    pub port_name: String,
    pub binding_name: String,
}

/// An operation of a service, listed by the explorer without the request body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WsdlOperation {
    pub id: String,
    pub name: String,
    pub soap_version: String,
    pub soap_action: String,
    pub endpoint_count: usize,
}

/// A service of an imported file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WsdlService {
    pub id: String,
    pub name: String,
    pub operations: Vec<WsdlOperation>,
}

/// An imported WSDL as the explorer shows it. `project_id` is an empty string for
/// the no-project view, which is how the record stores it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WsdlFileSummary {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub source_url: String,
    pub warnings: Vec<String>,
    pub services: Vec<WsdlService>,
    pub imported_at: String,
    /// The position in the order the explorer lists files.
    #[serde(default)]
    pub sort_order: i64,
}

/// An operation's endpoints and the names the operation row needs, kept beside the
/// document text in IndexedDB so the tree can be rebuilt without re-parsing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WsdlOperationEntry {
    pub id: String,
    pub name: String,
    pub soap_action: String,
    pub input_element: String,
    pub output_element: String,
    pub input_template: String,
    pub endpoints: Vec<WsdlEndpoint>,
}

/// A service entry with the operation entries that carry the request templates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WsdlServiceEntry {
    pub id: String,
    pub name: String,
    pub operations: Vec<WsdlOperationEntry>,
}

/// Everything an imported file holds in IndexedDB: the tree with templates and the
/// document text the download button serves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct WsdlFileRecord {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub source_url: String,
    pub warnings: Vec<String>,
    pub imported_at: String,
    #[serde(default)]
    pub sort_order: i64,
    pub raw_xml: String,
    pub services: Vec<WsdlServiceEntry>,
}

impl WsdlFileRecord {
    /// The explorer's shape: the tree without templates and the document text.
    pub fn summary(&self) -> WsdlFileSummary {
        WsdlFileSummary {
            id: self.id.clone(),
            project_id: self.project_id.clone(),
            name: self.name.clone(),
            source_url: self.source_url.clone(),
            warnings: self.warnings.clone(),
            imported_at: self.imported_at.clone(),
            sort_order: self.sort_order,
            services: self
                .services
                .iter()
                .map(|service| WsdlService {
                    id: service.id.clone(),
                    name: service.name.clone(),
                    operations: service
                        .operations
                        .iter()
                        .map(|operation| WsdlOperation {
                            id: operation.id.clone(),
                            name: operation.name.clone(),
                            soap_version: operation
                                .endpoints
                                .first()
                                .map(|endpoint| endpoint.soap_version.clone())
                                .unwrap_or_else(|| crate::domain::wsdl::SOAP_VERSION_11.to_owned()),
                            soap_action: operation.soap_action.clone(),
                            endpoint_count: operation.endpoints.len(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// What an import reports: the file it wrote and whether the URL was already there.
#[derive(Clone, Debug, PartialEq)]
pub struct WsdlImportResult {
    pub summary: WsdlFileSummary,
    pub reimported: bool,
    pub warnings: Vec<String>,
}

/// What the request panel holds for one operation, including the stored answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WsdlState {
    pub endpoint_id: String,
    pub request_body: String,
    pub headers: Vec<HeaderRow>,
    pub save_response: bool,
    pub response_body: String,
    pub response_headers: Vec<HeaderRow>,
    pub raw_request: String,
    /// The status line the server answered with (`HTTP/1.1 200 OK`). `""` means no
    /// status is known, so the Raw response tab has no first line instead of an
    /// invented one.
    #[serde(default)]
    pub response_status_line: String,
}

impl Default for WsdlState {
    fn default() -> Self {
        Self {
            endpoint_id: String::new(),
            request_body: String::new(),
            headers: Vec::new(),
            save_response: false,
            response_body: String::new(),
            response_headers: Vec::new(),
            raw_request: String::new(),
            response_status_line: String::new(),
        }
    }
}

/// One operation as the request panel sees it: its names, its endpoints and its state.
#[derive(Clone, Debug, PartialEq)]
pub struct WsdlOperationDetail {
    pub id: String,
    pub name: String,
    pub service_id: String,
    pub service_name: String,
    pub file_id: String,
    pub soap_version: String,
    pub soap_action: String,
    pub input_element: String,
    pub output_element: String,
    pub input_template: String,
    pub endpoints: Vec<WsdlEndpoint>,
    pub state: WsdlState,
}

/// What the request panel sends back to be stored for one operation.
#[derive(Clone, Debug, PartialEq)]
pub struct WsdlOperationInput {
    pub operation_id: String,
    pub endpoint_id: String,
    pub request_body: String,
    pub headers: Vec<HeaderRow>,
    pub save_response: bool,
}

/// What the explorer had open: a project (or the no-project view) and an operation.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct WsdlSelection {
    pub project_id: Option<String>,
    pub operation_id: Option<String>,
}
