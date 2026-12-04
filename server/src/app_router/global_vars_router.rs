use std::collections::HashMap;
use std::sync::Arc;

use axum::{Json, extract::State};
use model::global_vars::{
    MAX_SECRET_BYTES, Missing, SecretRenameRequest, SecretRequest, SecretSetRequest, SecretSupport,
    VarReveal, expand_request, request_has_template, request_template_names, request_var_values,
};
use model::restclient::rest_client_request::RestClientRequest;
use tokio::task::spawn_blocking;

use crate::common::{app_error::AppError, app_state::AppState, secrets::SecretStore};

/// The account a value is kept under. Names are case-insensitive, so `Token` and
/// `token` share one entry.
fn account(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn store(app_state: &AppState) -> Result<Arc<dyn SecretStore>, AppError> {
    app_state.secrets.clone().ok_or_else(|| AppError::BadRequest("desktop-only".to_owned()))
}

async fn blocking<T, F>(work: F) -> Result<T, AppError>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    spawn_blocking(work)
        .await
        .map_err(|error| AppError::SystemError(error.to_string()))?
        .map_err(AppError::BadRequest)
}

/// The page asks once so the web build can leave the secure column out.
#[axum::debug_handler]
pub async fn secret_support_handler(State(app_state): State<AppState>) -> Json<SecretSupport> {
    Json(SecretSupport { supported: app_state.secrets.is_some() })
}

#[axum::debug_handler]
pub async fn secret_reveal_handler(
    State(app_state): State<AppState>,
    Json(request): Json<SecretRequest>,
) -> Result<Json<VarReveal>, AppError> {
    let store = store(&app_state)?;
    let key = account(&request.name);
    let lookup = key.clone();
    let value = blocking(move || store.get(&lookup)).await?;

    match value {
        Some(value) => Ok(Json(VarReveal { value })),
        None => Err(AppError::NotFound(format!("secret-missing:{key}"))),
    }
}

#[axum::debug_handler]
pub async fn secret_set_handler(
    State(app_state): State<AppState>,
    Json(request): Json<SecretSetRequest>,
) -> Result<(), AppError> {
    let store = store(&app_state)?;
    if request.value.len() > MAX_SECRET_BYTES {
        return Err(AppError::BadRequest("secret-too-large".to_owned()));
    }

    let key = account(&request.name);
    if request.value.is_empty() {
        blocking(move || store.delete(&key)).await?;
    } else {
        let value = request.value;
        blocking(move || store.set(&key, &value)).await?;
    }
    Ok(())
}

#[axum::debug_handler]
pub async fn secret_delete_handler(
    State(app_state): State<AppState>,
    Json(request): Json<SecretRequest>,
) -> Result<(), AppError> {
    let store = store(&app_state)?;
    let key = account(&request.name);
    blocking(move || store.delete(&key)).await?;
    Ok(())
}

/// Renaming keeps the secret: the account is derived from the name, so the value is
/// read under the old name and written under the new one before the old entry goes.
#[axum::debug_handler]
pub async fn secret_rename_handler(
    State(app_state): State<AppState>,
    Json(request): Json<SecretRenameRequest>,
) -> Result<(), AppError> {
    let store = store(&app_state)?;
    let from = account(&request.from);
    let to = account(&request.to);
    if from == to {
        return Ok(());
    }

    let missing = format!("secret-missing:{from}");
    blocking(move || -> Result<(), String> {
        match store.get(&from)? {
            Some(value) => {
                store.set(&to, &value)?;
                store.delete(&from)?;
                Ok(())
            }
            None => Err(missing),
        }
    })
    .await
}

/// Expands every template of a request in one pass. The page sends the plain values
/// along, so they are expanded here rather than in the browser: a value containing
/// `{{ name }}` can never be expanded twice. A secure name is read from the credential
/// store, and a build without one refuses instead of sending the template literally.
pub async fn expand_variables(
    app_state: &AppState,
    request: &RestClientRequest,
) -> Result<(RestClientRequest, Vec<String>), AppError> {
    let names = request_template_names(request);
    if !request_has_template(request) {
        // Nothing to expand; the plain values the page sent are dropped so they do not
        // ride along on a request that never used them.
        return Ok((request.clone().with_vars(HashMap::new()), Vec::new()));
    }
    if names.is_empty() {
        // A template that is not in a supported position (host, path, header name) is
        // still rejected instead of being sent literally.
        return Ok((
            expand_request(request, &HashMap::new(), Missing::Error)
                .map_err(AppError::BadRequest)?,
            Vec::new(),
        ));
    }

    // The plain values travel with the request; only the names that are still
    // unresolved are looked up in the credential store. The two maps stay apart so a
    // plain value is never masked in the dump: only a secret is redacted.
    let mut values: HashMap<String, String> =
        request_var_values(request).into_iter().filter(|(name, _)| names.contains(name)).collect();
    let wanted: Vec<String> =
        names.iter().filter(|name| !values.contains_key(*name)).cloned().collect();

    let secrets: Vec<String> = if wanted.is_empty() {
        Vec::new()
    } else {
        // A build without a credential store has no secure variables at all, so a name
        // that is not a plain value simply does not exist there; saying so reads better
        // than blaming the desktop-only feature for a typo.
        let Some(store) = app_state.secrets.clone() else {
            return Err(AppError::BadRequest(format!("unknown-var:{}", wanted[0])));
        };
        let resolved: HashMap<String, String> = blocking(move || {
            let mut values = HashMap::new();
            for name in wanted {
                let value = match store.get(&name)? {
                    Some(value) if !value.is_empty() => value,
                    _ => return Err(format!("secret-missing:{name}")),
                };
                values.insert(name, value);
            }
            Ok(values)
        })
        .await?;
        let secrets = resolved.values().cloned().collect();
        values.extend(resolved);
        secrets
    };

    let expanded = expand_request(request, &values, Missing::Error)
        .map_err(AppError::BadRequest)?
        .with_vars(HashMap::new());
    Ok((expanded, secrets))
}
