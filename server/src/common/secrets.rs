use std::fmt::Debug;
use std::sync::Arc;

/// The OS credential store, used for secure global variables. The desktop shell
/// provides the keyring-backed implementation; the web build leaves it `None`, so a
/// secure value never exists on a shared server.
pub trait SecretStore: Send + Sync + Debug {
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn set(&self, account: &str, value: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

pub type Secrets = Arc<dyn SecretStore>;
