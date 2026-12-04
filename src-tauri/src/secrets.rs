use keyring::Entry;
use model::global_vars::KEYRING_SERVICE;
use server::common::secrets::SecretStore;

/// The desktop credential store. Every secret is one entry of the app's keyring
/// service; the account is the lowercase variable name, so a rename moves the value.
#[derive(Debug)]
pub struct KeyringSecrets;

impl KeyringSecrets {
    pub fn new() -> Self {
        Self
    }

    fn entry(account: &str) -> Result<Entry, String> {
        Entry::new(KEYRING_SERVICE, account).map_err(|error| format!("secret-store:{error}"))
    }
}

impl SecretStore for KeyringSecrets {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        match Self::entry(account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            // A deleted variable and a locked store read the same way here; the UI
            // reports a missing secret either way, and plain variables keep working.
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(format!("secret-store:{error}")),
        }
    }

    fn set(&self, account: &str, value: &str) -> Result<(), String> {
        Self::entry(account)?.set_password(value).map_err(|error| format!("secret-store:{error}"))
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        match Self::entry(account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(format!("secret-store:{error}")),
        }
    }
}
