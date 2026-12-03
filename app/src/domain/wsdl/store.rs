//! Persistence for imported WSDL files and the per-operation request state.
//!
//! IndexedDB holds what is too big for LocalStorage: the parsed tree of every file
//! with its document text, and one state row per operation. LocalStorage keeps only
//! the pane sizes, which are keyed by operation id and removed with the file.

use std::collections::HashMap;

use serde_json::Value;
use url::Url;
use uuid::Uuid;

use crate::common::indexed_local_store::{
    get_object_from_indexed_db, indexed_db_delete_key, indexed_db_delete_keys,
    indexed_db_get_objects, indexed_db_save_object,
};
use crate::common::local_store::delete_local_store_value;
use crate::domain::wsdl::{ID_SEPARATOR, parser::ParsedFile, types::*, util::*, xsd::XsdIndex};

pub const PROJECTS_STORE: &str = "wsdl_projects";
pub const FILES_STORE: &str = "wsdl_files";
pub const STATE_STORE: &str = "wsdl_operation_state";

/// The LocalStorage key prefix of the pane sizes of an operation; they belong to the
/// operation's tree, so a deleted file stops leaking keys.
pub const LAYOUT_PREFIX: &str = "wsdl.layout.";

/// The moment a row was written, spelled as ISO text so a tie in the sort order reads
/// the same way a timestamp does.
fn timestamp() -> String {
    web_sys::js_sys::Date::new(&web_sys::wasm_bindgen::JsValue::from_f64(web_sys::js_sys::Date::now()))
        .to_iso_string()
        .into()
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| format!("storage: {error}"))
}

fn from_value<T: serde::de::DeserializeOwned>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|error| format!("storage: {error}"))
}

fn storage_error(error: rexie::Error) -> String {
    format!("storage: {error}")
}

/// The key of the pane sizes of one operation.
pub fn layout_key(operation_id: &str) -> String {
    format!("{LAYOUT_PREFIX}{operation_id}")
}

/// Projects in the order the explorer lists them: manually moved first, then by the
/// moment of creation, and the id breaks a tie. IndexedDB gives keys, not this order,
/// so it is computed here.
fn sort_projects(projects: &mut Vec<WsdlProject>) {
    projects.sort_by(|left, right| {
        left.sort_order
            .cmp(&right.sort_order)
            .then_with(|| left.created_at.cmp(&right.created_at))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn sort_files(files: &mut Vec<WsdlFileRecord>) {
    files.sort_by(|left, right| {
        left.sort_order
            .cmp(&right.sort_order)
            .then_with(|| left.imported_at.cmp(&right.imported_at))
            .then_with(|| left.id.cmp(&right.id))
    });
}

async fn read_projects() -> Result<Vec<WsdlProject>, String> {
    let mut projects = Vec::new();
    for value in indexed_db_get_objects(PROJECTS_STORE).await.map_err(storage_error)? {
        projects.push(from_value::<WsdlProject>(value)?);
    }
    sort_projects(&mut projects);
    Ok(projects)
}

async fn read_project(id: &str) -> Result<Option<WsdlProject>, String> {
    match get_object_from_indexed_db(PROJECTS_STORE, id).await.map_err(storage_error)? {
        Some(map) => Ok(Some(from_value::<WsdlProject>(Value::Object(map))?)),
        None => Ok(None),
    }
}

pub async fn list_projects() -> Result<Vec<WsdlProject>, String> {
    read_projects().await
}

pub async fn create_project(name: &str) -> Result<WsdlProject, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("name-required: a project needs a name".to_owned());
    }

    let projects = read_projects().await?;
    let sort_order = projects.iter().map(|project| project.sort_order).max().unwrap_or(-1) + 1;

    let project = WsdlProject {
        id: Uuid::new_v4().to_string(),
        name: name.to_owned(),
        created_at: timestamp(),
        sort_order,
    };

    indexed_db_save_object(PROJECTS_STORE, &project.id, &to_json(&project)?)
        .await
        .map_err(storage_error)?;

    Ok(project)
}

pub async fn rename_project(id: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("name-required: a project needs a name".to_owned());
    }

    let mut project = read_project(id)
        .await?
        .ok_or_else(|| format!("not-found: no WSDL project with id {id}"))?;
    project.name = name.to_owned();

    indexed_db_save_object(PROJECTS_STORE, id, &to_json(&project)?).await.map_err(storage_error)
}

/// Deletes a project together with everything it owns: its files, the states of their
/// operations and the pane sizes keyed by those operations. The project row goes last
/// so a failed cascade never leaves files pointing at a project that is gone.
pub async fn delete_project(id: &str) -> Result<(), String> {
    for file in read_files().await? {
        if file.project_id == id {
            remove_file(&file).await?;
        }
    }

    indexed_db_delete_key(PROJECTS_STORE, id).await.map_err(storage_error)
}

async fn read_files() -> Result<Vec<WsdlFileRecord>, String> {
    let mut files = Vec::new();
    for value in indexed_db_get_objects(FILES_STORE).await.map_err(storage_error)? {
        files.push(from_value::<WsdlFileRecord>(value)?);
    }
    sort_files(&mut files);
    Ok(files)
}

async fn read_file(id: &str) -> Result<Option<WsdlFileRecord>, String> {
    match get_object_from_indexed_db(FILES_STORE, id).await.map_err(storage_error)? {
        Some(map) => Ok(Some(from_value::<WsdlFileRecord>(Value::Object(map))?)),
        None => Ok(None),
    }
}

/// The tree the explorer shows: every file with its services and operations, without
/// the request templates and the document text.
pub async fn list_files() -> Result<Vec<WsdlFileSummary>, String> {
    Ok(read_files().await?.iter().map(WsdlFileRecord::summary).collect())
}

/// The document text of an imported file, which the download button serves.
pub async fn file_raw(id: &str) -> Result<Option<String>, String> {
    Ok(read_file(id).await?.map(|file| file.raw_xml))
}

/// Deletes a file and everything it owns. The states go first because they are found
/// through the tree, which has to still exist while they are looked up.
pub async fn delete_file(id: &str) -> Result<(), String> {
    let Some(file) = read_file(id).await? else {
        return Ok(());
    };
    remove_file(&file).await
}

async fn remove_file(file: &WsdlFileRecord) -> Result<(), String> {
    let ids: Vec<String> = file
        .services
        .iter()
        .flat_map(|service| service.operations.iter().map(|operation| operation.id.clone()))
        .collect();

    if !ids.is_empty() {
        let keys: Vec<&str> = ids.iter().map(String::as_str).collect();
        indexed_db_delete_keys(STATE_STORE, &keys).await.map_err(storage_error)?;
    }

    for id in &ids {
        delete_local_store_value(&layout_key(id));
    }

    indexed_db_delete_key(FILES_STORE, &file.id).await.map_err(storage_error)
}

/// The number of operations of a file whose stored body is text the user wrote
/// themselves: a body that differs from the template the last import generated and is
/// not blank. A state row exists only after the operation was opened, so an operation
/// nobody has seen can never count as edited.
pub async fn edited_templates_count(file_id: &str) -> Result<usize, String> {
    let Some(file) = read_file(file_id).await? else {
        return Ok(0);
    };

    let mut count = 0;
    for service in &file.services {
        for operation in &service.operations {
            let Some(state) = read_state(&operation.id).await? else {
                continue;
            };
            if !state.request_body.trim().is_empty()
                && state.request_body != operation.input_template
            {
                count += 1;
            }
        }
    }
    Ok(count)
}

async fn read_state(operation_id: &str) -> Result<Option<WsdlState>, String> {
    match get_object_from_indexed_db(STATE_STORE, operation_id).await.map_err(storage_error)? {
        Some(map) => Ok(Some(from_value::<WsdlState>(Value::Object(map))?)),
        None => Ok(None),
    }
}

async fn write_state(operation_id: &str, state: &WsdlState) -> Result<(), String> {
    indexed_db_save_object(STATE_STORE, operation_id, &to_json(state)?).await.map_err(storage_error)
}

/// Reports a warning once: the same code found in two parts is one line in the UI.
fn push_warning(warnings: &mut Vec<String>, text: &str) {
    if !text.is_empty() && !warnings.iter().any(|known| known == text) {
        warnings.push(text.to_owned());
    }
}

/// The request skeleton of an operation's input part. A part whose element cannot be
/// resolved produces an empty template plus a warning rather than a failed import, so
/// the operation stays openable and editable.
fn template_for(
    dom: &crate::domain::wsdl::parser::XmlDom,
    index: &XsdIndex,
    reference: Option<&(String, String)>,
) -> (String, Vec<String>) {
    let Some((uri, local)) = reference else {
        return (String::new(), Vec::new());
    };

    let fragment = crate::domain::wsdl::xsd::body_template(dom, index, dom.root(), uri, local);
    (fragment.xml, fragment.warnings)
}

/// The endpoint ids already in use for this file, keyed by the operation and the
/// address they point at, so a re-import of the same document keeps them and the state
/// that names one of them stays valid.
fn kept_endpoint_ids(file: &WsdlFileRecord) -> HashMap<(String, String, String), String> {
    let mut kept = HashMap::new();
    for service in &file.services {
        for operation in &service.operations {
            for endpoint in &operation.endpoints {
                kept.entry((
                    operation.id.clone(),
                    endpoint.url.clone(),
                    endpoint.soap_version.clone(),
                ))
                .or_insert_with(|| endpoint.id.clone());
            }
        }
    }
    kept
}

/// Stores a parsed document: a file whose URL was imported into the same project
/// before keeps its id, so the operation ids derived from it — and the request state
/// stored under them — survive a re-import.
///
/// `reset_templates` rewrites the request bodies of the file's operations from the
/// freshly generated templates; the UI only asks for it after the user agreed to lose
/// their edits.
pub async fn persist_file(
    project_id: &str,
    endpoint: &Url,
    source: &str,
    parsed: &ParsedFile,
    reset_templates: bool,
) -> Result<WsdlImportResult, String> {
    let existing = find_file(project_id, endpoint.as_str()).await?;
    let reimported = existing.is_some();

    let file_id =
        existing.as_ref().map(|file| file.id.clone()).unwrap_or_else(|| Uuid::new_v4().to_string());

    let kept = existing.as_ref().map(kept_endpoint_ids).unwrap_or_default();

    let sort_order = existing.as_ref().map(|file| file.sort_order).unwrap_or({
        let highest = read_files().await?.iter().map(|file| file.sort_order).max().unwrap_or(-1);
        highest + 1
    });

    let index = XsdIndex::build(&parsed.dom);
    let mut extra: Vec<String> = Vec::new();
    let mut services: Vec<WsdlServiceEntry> = Vec::new();

    for service in &parsed.services {
        let sid = service_id(&file_id, &service.name);
        let mut operations: Vec<WsdlOperationEntry> = Vec::new();

        for operation in &service.operations {
            let operation_id = operation_id(&sid, &operation.name);
            let (template, found) = template_for(&parsed.dom, &index, operation.input_ref.as_ref());
            for warning in found {
                push_warning(&mut extra, &warning);
            }

            // Two ports of the same binding address the same URL under the same
            // version: the operation would list the same endpoint twice, so only the
            // first of them is kept.
            let mut seen: Vec<(String, String)> = Vec::new();
            let mut endpoints: Vec<WsdlEndpoint> = Vec::new();
            for endpoint in &operation.endpoints {
                let address = (endpoint.url.clone(), endpoint.soap_version.clone());
                if seen.contains(&address) {
                    continue;
                }
                seen.push(address.clone());

                let id = kept
                    .get(&(operation_id.clone(), address.0.clone(), address.1.clone()))
                    .cloned()
                    .unwrap_or_else(|| Uuid::new_v4().to_string());

                endpoints.push(WsdlEndpoint {
                    id,
                    url: address.0,
                    soap_version: address.1,
                    soap_action: endpoint.soap_action.clone(),
                    port_name: endpoint.port_name.clone(),
                    binding_name: endpoint.binding_name.clone(),
                });
            }

            // A state row exists only once the operation has been opened, so an
            // operation nobody has seen has no body to rewrite.
            if reset_templates && let Some(stored) = read_state(&operation_id).await? {
                write_state(&operation_id, &WsdlState { request_body: template.clone(), ..stored })
                    .await?;
            }

            operations.push(WsdlOperationEntry {
                id: operation_id,
                name: operation.name.clone(),
                soap_action: operation.soap_action.clone(),
                input_element: operation.input_element.clone(),
                output_element: operation.output_element.clone(),
                input_template: template,
                endpoints,
            });
        }

        services.push(WsdlServiceEntry { id: sid, name: service.name.clone(), operations });
    }

    let mut warnings = parsed.warnings.clone();
    for text in extra {
        push_warning(&mut warnings, &text);
    }

    let record = WsdlFileRecord {
        id: file_id.clone(),
        project_id: project_id.to_owned(),
        name: display_name(endpoint),
        source_url: endpoint.as_str().to_owned(),
        warnings: warnings.clone(),
        imported_at: timestamp(),
        sort_order,
        raw_xml: source.to_owned(),
        services,
    };

    let summary = record.summary();
    indexed_db_save_object(FILES_STORE, &record.id, &to_json(&record)?)
        .await
        .map_err(storage_error)?;

    Ok(WsdlImportResult { summary, reimported, warnings })
}

/// Reads the file row of a URL already imported into the same project. An empty
/// project id is the no-project view, compared by the empty string itself.
async fn find_file(project_id: &str, url: &str) -> Result<Option<WsdlFileRecord>, String> {
    Ok(read_files()
        .await?
        .into_iter()
        .find(|file| file.project_id == project_id && file.source_url == url))
}

/// Finds the file, service and operation entry behind an operation id, which is built
/// from those three names.
async fn locate_operation(
    operation_id: &str,
) -> Result<Option<(String, WsdlServiceEntry, WsdlOperationEntry)>, String> {
    let Some(file_id) = operation_id.split(ID_SEPARATOR).next() else {
        return Ok(None);
    };
    let Some(file) = read_file(file_id).await? else {
        return Ok(None);
    };

    for service in file.services.iter() {
        for entry in service.operations.iter() {
            if entry.id == operation_id {
                return Ok(Some((file.id.clone(), service.clone(), entry.clone())));
            }
        }
    }
    Ok(None)
}

/// Reads one operation with its endpoints and its saved state: the first open writes
/// the generated template and the first endpoint, and the mandatory headers are always
/// recomputed from the operation's action and the selected endpoint's version.
pub async fn operation_detail(operation_id: &str) -> Result<WsdlOperationDetail, String> {
    let Some((file_id, service, entry)) = locate_operation(operation_id).await? else {
        return Err(format!("not-found: no WSDL operation with id {operation_id}"));
    };

    let first = entry.endpoints.first().map(|endpoint| endpoint.id.clone()).unwrap_or_default();

    let mut state = match read_state(operation_id).await? {
        Some(state) => state,
        None => WsdlState {
            endpoint_id: first.clone(),
            request_body: entry.input_template.clone(),
            ..WsdlState::default()
        },
    };

    // An endpoint id the operation does not own — one a re-import replaced — is not
    // remembered: the selection falls back to the first endpoint, and the version the
    // headers are built from follows the value written here.
    if !entry.endpoints.iter().any(|endpoint| endpoint.id == state.endpoint_id) {
        state.endpoint_id = first;
    }

    let version = version_of(&entry.endpoints, &state.endpoint_id);
    let locked = locked_headers(&version, &entry.soap_action);
    state.headers = merge_locked_headers(
        &locked,
        &editable_for_save(&version, &entry.soap_action, &state.headers),
    );

    // Reading an operation is also what canonicalizes its row, so a row written by an
    // older build or left behind by a re-import ends up with the headers the file
    // mandates and a selection that exists.
    write_state(operation_id, &state).await?;

    let mut endpoints = entry.endpoints.clone();
    for endpoint in endpoints.iter_mut() {
        endpoint.soap_action = entry.soap_action.clone();
    }

    Ok(WsdlOperationDetail {
        id: operation_id.to_owned(),
        name: entry.name.clone(),
        service_id: service.id.clone(),
        service_name: service.name.clone(),
        file_id,
        soap_version: version,
        soap_action: entry.soap_action.clone(),
        input_element: entry.input_element.clone(),
        output_element: entry.output_element.clone(),
        input_template: entry.input_template.clone(),
        endpoints,
        state,
    })
}

/// Stores what the user typed, keeping the stored answer untouched. A selected
/// endpoint that is not part of the operation is cleared rather than remembered,
/// because a re-import can replace it.
pub async fn save_operation_state(input: &WsdlOperationInput) -> Result<(), String> {
    let Some((_, _, entry)) = locate_operation(&input.operation_id).await? else {
        return Err(format!("not-found: no WSDL operation with id {}", input.operation_id));
    };

    let endpoint_id = if entry.endpoints.iter().any(|endpoint| endpoint.id == input.endpoint_id) {
        input.endpoint_id.clone()
    } else {
        String::new()
    };

    let version = version_of(&entry.endpoints, &endpoint_id);
    let locked = locked_headers(&version, &entry.soap_action);
    let stored = read_state(&input.operation_id).await?.unwrap_or_default();

    let state = WsdlState {
        endpoint_id,
        request_body: input.request_body.clone(),
        headers: merge_locked_headers(
            &locked,
            &editable_for_save(&version, &entry.soap_action, &input.headers),
        ),
        save_response: input.save_response,
        ..stored
    };

    write_state(&input.operation_id, &state).await
}

/// Keeps the answer of a finished call so the operation shows it again later.
pub async fn store_response(
    operation_id: &str,
    body: &str,
    headers: &[HeaderRow],
    raw_request: &str,
    status_line: &str,
) -> Result<(), String> {
    let stored = read_state(operation_id).await?.unwrap_or_default();

    let state = WsdlState {
        response_body: body.to_owned(),
        response_headers: headers.to_vec(),
        raw_request: raw_request.to_owned(),
        response_status_line: status_line.to_owned(),
        ..stored
    };
    write_state(operation_id, &state).await
}

/// Empties the stored answer without touching the request the user wrote.
pub async fn drop_response(operation_id: &str) -> Result<(), String> {
    let stored = read_state(operation_id).await?.unwrap_or_default();

    let state = WsdlState {
        response_body: String::new(),
        response_headers: Vec::new(),
        raw_request: String::new(),
        response_status_line: String::new(),
        ..stored
    };
    write_state(operation_id, &state).await
}
