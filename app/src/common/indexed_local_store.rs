use rexie::*;
use serde_json::{Map, Value};

pub async fn indexed_db_save_prop_value(
    store_name: &str,
    id: &str,
    prop_name: &str,
    prop_value: &str,
) -> Result<()> {
    let database = init_db().await?;

    save_prop_value(&database, store_name, id, prop_name, prop_value).await?;

    Ok(())
}

pub async fn get_prop_value_from_indexed_db(
    store_name: &str,
    id: &str,
    prop_name: &str,
) -> Result<Option<String>> {
    let database = init_db().await?;

    if let Some(value) = get_store_object(&database, store_name, id).await?
        && let Some(value) = value.as_object()
        && let Some(value) = value.get(prop_name)
        && let Some(value) = value.as_str()
    {
        return Ok(Some(value.to_owned()));
    }

    Ok(None)
}

pub async fn get_object_from_indexed_db(
    store_name: &str,
    id: &str,
) -> Result<Option<Map<String, Value>>> {
    let database = init_db().await?;

    if let Some(value) = get_store_object(&database, store_name, id).await?
        && let Some(value) = value.as_object()
    {
        return Ok(Some(value.clone()));
    }

    Ok(None)
}

pub async fn indexed_db_delete_key(store_name: &str, id: &str) -> Result<()> {
    let database = init_db().await?;

    Ok(delete_key(&database, store_name, id).await?)
}

/// Stores a whole JSON object under `id`, replacing whatever was there.
pub async fn indexed_db_save_object(store_name: &str, id: &str, value: &Value) -> Result<()> {
    let database = init_db().await?;
    let transaction = database.transaction(&[store_name], TransactionMode::ReadWrite)?;

    let store = transaction.store(store_name)?;
    // A JSON value always converts to a JS object, so the conversion cannot fail.
    let object = serde_wasm_bindgen::to_value(value).unwrap();
    store.put(&object, Some(&id.into())).await?;
    transaction.done().await?;

    Ok(())
}

/// Every object of a store, in key order. The caller sorts them the way the list is
/// shown, because IndexedDB orders by key and not by insertion.
pub async fn indexed_db_get_objects(store_name: &str) -> Result<Vec<Value>> {
    let database = init_db().await?;
    let transaction = database.transaction(&[store_name], TransactionMode::ReadOnly)?;

    let store = transaction.store(store_name)?;
    let mut values = Vec::new();
    for value in store.get_all(None, None).await? {
        if let Some(value) = serde_wasm_bindgen::from_value::<Option<Value>>(value).unwrap() {
            values.push(value);
        }
    }
    transaction.done().await?;

    Ok(values)
}

/// Replaces several objects in one transaction, so a tree is never half-written.
pub async fn indexed_db_save_objects(store_name: &str, items: &[(String, Value)]) -> Result<()> {
    let database = init_db().await?;
    let transaction = database.transaction(&[store_name], TransactionMode::ReadWrite)?;

    let store = transaction.store(store_name)?;
    for (id, value) in items {
        let object = serde_wasm_bindgen::to_value(value).unwrap();
        store.put(&object, Some(&id.into())).await?;
    }
    transaction.done().await?;

    Ok(())
}

/// Deletes several keys in one transaction.
pub async fn indexed_db_delete_keys(store_name: &str, ids: &[&str]) -> Result<()> {
    let database = init_db().await?;
    let transaction = database.transaction(&[store_name], TransactionMode::ReadWrite)?;

    let store = transaction.store(store_name)?;
    for id in ids {
        store.delete((*id).into()).await?;
    }
    transaction.done().await?;

    Ok(())
}

async fn init_db() -> Result<Rexie> {
    let rexie = Rexie::builder("webdev_useful_tools_db")
        .version(3)
        .add_object_store(ObjectStore::new("xml"))
        .add_object_store(ObjectStore::new("json"))
        .add_object_store(ObjectStore::new("compare"))
        .add_object_store(ObjectStore::new("rc_request_response"))
        .add_object_store(ObjectStore::new("wsdl_projects"))
        .add_object_store(ObjectStore::new("wsdl_files"))
        .add_object_store(ObjectStore::new("wsdl_operation_state"))
        .add_object_store(ObjectStore::new("global_vars"))
        .build()
        .await?;

    Ok(rexie)
}

async fn save_prop_value(
    database: &Rexie,
    store_name: &str,
    id: &str,
    prop_name: &str,
    prop_value: &str,
) -> Result<Option<String>> {
    let transaction = database.transaction(&[store_name], TransactionMode::ReadWrite)?;

    let store = transaction.store(store_name)?;

    if let Some(data_js) = store.get(id.into()).await? {
        let data: Option<serde_json::Value> = serde_wasm_bindgen::from_value(data_js).unwrap();
        if let Some(mut data) = data {
            if let Some(data) = data.as_object_mut() {
                data.insert(prop_name.to_owned(), prop_value.into());

                let data_js = serde_wasm_bindgen::to_value(&data).unwrap();
                let id = store.put(&data_js, Some(&id.into())).await?;
                transaction.done().await?;

                return Ok(id.as_string());
            }
        }
    } else {
        let data = serde_json::json!({
            prop_name: prop_value,
        });

        let data_js = serde_wasm_bindgen::to_value(&data).unwrap();
        let id = store.add(&data_js, Some(&id.into())).await?;
        transaction.done().await?;

        return Ok(id.as_string());
    }

    return Ok(None);
}

async fn get_store_object(database: &Rexie, store_name: &str, id: &str) -> Result<Option<Value>> {
    let transaction = database.transaction(&[store_name], TransactionMode::ReadOnly)?;

    let store = transaction.store(store_name)?;
    if let Some(data_js) = store.get(id.into()).await? {
        let data: Option<serde_json::Value> = serde_wasm_bindgen::from_value(data_js).unwrap();
        return Ok(data);
    } else {
        return Ok(None);
    }
}

async fn delete_key(database: &Rexie, store_name: &str, id: &str) -> Result<()> {
    let transaction = database.transaction(&[store_name], TransactionMode::ReadWrite)?;

    let store = transaction.store(store_name)?;

    store.delete(id.into()).await
}
