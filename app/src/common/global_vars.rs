//! Global variables: plain values live in IndexedDB, secure values in the desktop
//! credential store behind the local server. Only names and the secure flag are ever
//! stored on the page, so a secure value cannot leak into localStorage or a dump.

use std::collections::HashMap;

use gloo_net::http::Request;
use model::global_vars::{
    GlobalVarDto, GlobalVarInput, MAX_SECRET_BYTES, SecretRenameRequest, SecretRequest,
    SecretSetRequest, SecretSupport, VarReveal, is_valid_name,
};

use crate::common::indexed_local_store::{
    indexed_db_delete_key, indexed_db_get_objects, indexed_db_save_object,
};

const STORE: &str = "global_vars";

/// Why a variable could not be written: the page shows the reason in the name cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VarError {
    Unknown(String),
    SecretMissing(String),
    SecretStore(String),
    SecretTooLarge,
    DuplicateName(String),
    InvalidName(String),
    UnresolvedTemplate(String),
    InvalidValue(String, String),
    DesktopOnly,
    Storage(String),
    Transport(String),
}

impl VarError {
    /// Parses the code the server sends, so every surface reads the same failure the
    /// same way. A body that is not a code is shown as it arrived.
    pub fn parse(text: &str) -> Self {
        let trimmed = text.trim();
        if let Some(name) = trimmed.strip_prefix("unknown-var:") {
            return Self::Unknown(name.to_owned());
        }
        if let Some(name) = trimmed.strip_prefix("secret-missing:") {
            return Self::SecretMissing(name.to_owned());
        }
        if let Some(detail) = trimmed.strip_prefix("secret-store:") {
            return Self::SecretStore(detail.to_owned());
        }
        if trimmed == "secret-too-large" {
            return Self::SecretTooLarge;
        }
        if let Some(name) = trimmed.strip_prefix("duplicate-name:") {
            return Self::DuplicateName(name.to_owned());
        }
        if let Some(name) = trimmed.strip_prefix("invalid-name:") {
            return Self::InvalidName(name.to_owned());
        }
        if let Some(name) = trimmed.strip_prefix("unresolved-template:") {
            return Self::UnresolvedTemplate(name.to_owned());
        }
        if let Some(rest) = trimmed.strip_prefix("invalid-value:") {
            let (field, value) = rest.split_once('=').unwrap_or((rest, ""));
            return Self::InvalidValue(field.to_owned(), value.to_owned());
        }
        if trimmed == "desktop-only" {
            return Self::DesktopOnly;
        }
        Self::Transport(trimmed.to_owned())
    }

    pub fn is_name_error(&self) -> bool {
        matches!(self, Self::DuplicateName(_) | Self::InvalidName(_))
    }
}

fn transport_error(error: gloo_net::Error) -> VarError {
    VarError::Transport(error.to_string())
}

async fn response_error(response: gloo_net::http::Response) -> VarError {
    let text = response.text().await.unwrap_or_default();
    if text.is_empty() {
        VarError::Transport(format!("http status {}", response.status()))
    } else {
        VarError::parse(&text)
    }
}

/// Whether the desktop credential store is available. The web build answers `false`
/// and the page leaves the secure column out.
pub async fn secrets_supported() -> bool {
    let Ok(request) = Request::get("/global_vars_secret_support").build() else {
        return false;
    };
    match request.send().await {
        Ok(response) if response.ok() => match response.json::<SecretSupport>().await {
            Ok(support) => support.supported,
            Err(_) => false,
        },
        _ => false,
    }
}

pub async fn reveal_secret(name: &str) -> Result<String, VarError> {
    let request = Request::post("/global_vars_secret_reveal")
        .json(&SecretRequest { name: name.to_owned() })
        .map_err(transport_error)?;
    let response = request.send().await.map_err(transport_error)?;
    if !response.ok() {
        return Err(response_error(response).await);
    }
    response.json::<VarReveal>().await.map(|reveal| reveal.value).map_err(transport_error)
}

pub async fn set_secret(name: &str, value: &str) -> Result<(), VarError> {
    let request = Request::post("/global_vars_secret_set")
        .json(&SecretSetRequest { name: name.to_owned(), value: value.to_owned() })
        .map_err(transport_error)?;
    let response = request.send().await.map_err(transport_error)?;
    if !response.ok() {
        return Err(response_error(response).await);
    }
    Ok(())
}

pub async fn delete_secret(name: &str) -> Result<(), VarError> {
    let request = Request::post("/global_vars_secret_delete")
        .json(&SecretRequest { name: name.to_owned() })
        .map_err(transport_error)?;
    let response = request.send().await.map_err(transport_error)?;
    if !response.ok() {
        return Err(response_error(response).await);
    }
    Ok(())
}

pub async fn rename_secret(from: &str, to: &str) -> Result<(), VarError> {
    let request = Request::post("/global_vars_secret_rename")
        .json(&SecretRenameRequest { from: from.to_owned(), to: to.to_owned() })
        .map_err(transport_error)?;
    let response = request.send().await.map_err(transport_error)?;
    if !response.ok() {
        return Err(response_error(response).await);
    }
    Ok(())
}

fn now() -> String {
    web_sys::js_sys::Date::new(&web_sys::wasm_bindgen::JsValue::from_f64(
        web_sys::js_sys::Date::now(),
    ))
    .to_iso_string()
    .as_string()
    .unwrap_or_default()
}

/// Every stored variable, sorted by name the way the page lists it.
pub async fn load_vars() -> Result<Vec<GlobalVarDto>, VarError> {
    let values = indexed_db_get_objects(STORE)
        .await
        .map_err(|error| VarError::Storage(error.to_string()))?;

    let mut vars: Vec<GlobalVarDto> = values
        .into_iter()
        .filter_map(|value| serde_json::from_value::<GlobalVarDto>(value).ok())
        .collect();

    vars.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    Ok(vars)
}

fn check_name(name: &str, vars: &[GlobalVarDto], except_id: &str) -> Result<String, VarError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(VarError::InvalidName(String::new()));
    }
    if !is_valid_name(trimmed) {
        return Err(VarError::InvalidName(trimmed.to_owned()));
    }
    let taken = vars
        .iter()
        .any(|var| var.id != except_id && var.name.to_lowercase() == trimmed.to_lowercase());
    if taken {
        return Err(VarError::DuplicateName(trimmed.to_owned()));
    }
    Ok(trimmed.to_owned())
}

/// Creates a variable. A secure one keeps its value in the credential store, so only
/// the name reaches IndexedDB; the store is written first, and a failed row deletes it.
pub async fn create_var(
    vars: &[GlobalVarDto],
    input: &GlobalVarInput,
    secure_supported: bool,
) -> Result<GlobalVarDto, VarError> {
    let name = check_name(&input.name, vars, "")?;
    if input.secure && !secure_supported {
        return Err(VarError::DesktopOnly);
    }
    let value = input.value.clone().unwrap_or_default();
    if input.secure && value.len() > MAX_SECRET_BYTES {
        return Err(VarError::SecretTooLarge);
    }
    let id = uuid::Uuid::new_v4().to_string();
    let timestamp = now();
    let var = GlobalVarDto {
        id: id.clone(),
        name: name.clone(),
        secure: input.secure,
        value: if input.secure { None } else { Some(value.clone()) },
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };

    if input.secure && !value.is_empty() {
        set_secret(&name, &value).await?;
    }

    let stored =
        serde_json::to_value(&var).map_err(|error| VarError::Storage(error.to_string()))?;
    if let Err(error) = indexed_db_save_object(STORE, &id, &stored).await {
        if input.secure {
            let _ = delete_secret(&name).await;
        }
        return Err(VarError::Storage(error.to_string()));
    }
    Ok(var)
}

/// Rewrites a variable. Moving plain → secure stores the current value under the new
/// secret name; secure → plain pulls it back out and erases the store entry.
pub async fn update_var(
    vars: &[GlobalVarDto],
    id: &str,
    input: &GlobalVarInput,
    secure_supported: bool,
) -> Result<GlobalVarDto, VarError> {
    let existing = vars
        .iter()
        .find(|var| var.id == id)
        .cloned()
        .ok_or_else(|| VarError::Storage("Global variable not found".to_owned()))?;

    let name = check_name(&input.name, vars, id)?;
    if input.secure && !secure_supported {
        return Err(VarError::DesktopOnly);
    }
    if input.secure && input.value.as_ref().is_some_and(|value| value.len() > MAX_SECRET_BYTES) {
        return Err(VarError::SecretTooLarge);
    }

    let renamed = existing.name.to_lowercase() != name.to_lowercase();
    let mut var = existing.clone();
    var.name = name.clone();
    var.updated_at = now();

    match (existing.secure, input.secure) {
        (true, true) => {
            if renamed {
                // A secure row whose entry is already gone still renames: the new name
                // has nothing to move, and refusing would strand the row.
                match rename_secret(&existing.name, &name).await {
                    Ok(()) | Err(VarError::SecretMissing(_)) => {}
                    Err(error) => return Err(error),
                }
            }
            if let Some(value) = &input.value
                && !value.is_empty()
            {
                set_secret(&name, value).await?;
            }
            if input.value.as_deref() == Some("") {
                delete_secret(&name).await?;
            }
            var.secure = true;
            var.value = None;
        }
        (true, false) => {
            let value = match input.value.clone() {
                Some(value) => value,
                None => reveal_secret(&existing.name).await?,
            };
            delete_secret(&existing.name).await?;
            var.secure = false;
            var.value = Some(value);
        }
        (false, true) => {
            let value = input.value.clone().or(existing.value.clone()).unwrap_or_default();
            if !value.is_empty() {
                set_secret(&name, &value).await?;
            }
            var.secure = true;
            var.value = None;
        }
        (false, false) => {
            var.secure = false;
            var.value = Some(match input.value.clone() {
                Some(value) => value,
                None => existing.value.clone().unwrap_or_default(),
            });
        }
    }

    let stored =
        serde_json::to_value(&var).map_err(|error| VarError::Storage(error.to_string()))?;
    if let Err(error) = indexed_db_save_object(STORE, id, &stored).await {
        // The store entry and the row have to agree. Losing the secret makes a secure
        // row unusable, so a value that was moved out is put back where it came from.
        if existing.secure
            && !var.secure
            && let Some(value) = var.value.as_deref()
        {
            let _ = set_secret(&existing.name, value).await;
        }
        if !existing.secure
            && var.secure
            && input.value.as_deref().is_some_and(|value| !value.is_empty())
        {
            let _ = delete_secret(&name).await;
        }
        return Err(VarError::Storage(error.to_string()));
    }
    Ok(var)
}

/// Deletes a variable; a secure one loses its store entry first, so a failure there
/// leaves the row that still names it.
pub async fn delete_var(var: &GlobalVarDto) -> Result<(), VarError> {
    if var.secure {
        delete_secret(&var.name).await?;
    }
    indexed_db_delete_key(STORE, &var.id)
        .await
        .map_err(|error| VarError::Storage(error.to_string()))
}

/// The text a failed variable expansion shows. The same codes the server sends are
/// localized here, so a blocked send reads the same as a refused download.
pub fn describe_var_error(
    i18n: leptos_i18n::I18nContext<crate::i18n::Locale>,
    error: &VarError,
) -> String {
    use crate::i18n::*;
    match error {
        VarError::Unknown(name) => t_display!(i18n, vars_unknown, name = name.clone()).to_string(),
        VarError::SecretMissing(name) => {
            t_display!(i18n, vars_secret_missing, name = name.clone()).to_string()
        }
        VarError::SecretStore(detail) => {
            t_display!(i18n, vars_secret_store, detail = detail.clone()).to_string()
        }
        VarError::SecretTooLarge => t_string!(i18n, vars_secret_too_large).to_string(),
        VarError::DuplicateName(name) => {
            t_display!(i18n, vars_name_duplicate, name = name.clone()).to_string()
        }
        VarError::InvalidName(name) => {
            t_display!(i18n, vars_name_invalid, name = name.clone()).to_string()
        }
        VarError::UnresolvedTemplate(name) => {
            t_display!(i18n, vars_unresolved_template, name = name.clone()).to_string()
        }
        VarError::InvalidValue(field, value) => {
            t_display!(i18n, vars_invalid_value, field = field.clone(), value = value.clone())
                .to_string()
        }
        VarError::DesktopOnly => t_string!(i18n, vars_desktop_only_secure).to_string(),
        VarError::Storage(detail) | VarError::Transport(detail) => detail.clone(),
    }
}

/// Attaches the plain values a request needs. The expansion itself happens on the
/// server, once, so a value that happens to contain `{{ name }}` is never expanded
/// again; the page only supplies the plain half, and a secure name stays in the
/// credential store. A name that is stored nowhere is reported here, where the page
/// can point at the request, rather than as a server failure.
pub async fn attach_plain_values(
    request: &model::restclient::rest_client_request::RestClientRequest,
) -> Result<model::restclient::rest_client_request::RestClientRequest, VarError> {
    let names = model::global_vars::request_template_names(request);
    if names.is_empty() {
        return Ok(request.clone());
    }

    let vars = load_vars().await?;
    let mut values: HashMap<String, String> = HashMap::new();
    for name in &names {
        match vars.iter().find(|var| var.name.to_lowercase() == *name) {
            // A plain variable always resolves, even when it was stored without a value:
            // the server must not go looking for a secret under the same name.
            Some(var) if !var.secure => {
                values.insert(name.clone(), var.value.clone().unwrap_or_default());
            }
            Some(_) => {}
            None => return Err(VarError::Unknown(name.clone())),
        }
    }
    Ok(request.clone().with_vars(values))
}
