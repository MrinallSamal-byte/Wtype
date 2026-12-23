use crate::{Error, Result};
use keyring::api::CredentialStoreApi;
use std::collections::HashMap;
pub struct DesktopStore;
impl crate::credentials::Store for DesktopStore {
    fn save(&self, endpoint: &str, key: &str) -> Result<()> {
        save(endpoint, key)
    }
    fn delete(&self, endpoint: &str) -> Result<()> {
        delete(endpoint)
    }
}
/// The system's own key store, never a plaintext file.
#[cfg(target_os = "linux")]
fn store() -> Result<std::sync::Arc<impl CredentialStoreApi>> {
    // Connect only during explicit credential work, and bound bus
    // authentication independently of the interface.
    secret_store::Store::new_with_configuration(&HashMap::from([("connect-timeout", "10")]))
        .map_err(|_| Error::Secret)
}
#[cfg(windows)]
fn store() -> Result<std::sync::Arc<impl CredentialStoreApi>> {
    windows_keys::Store::new().map_err(|_| Error::Secret)
}
#[cfg(target_os = "macos")]
fn store() -> Result<std::sync::Arc<impl CredentialStoreApi>> {
    apple_keys::keychain::Store::new().map_err(|_| Error::Secret)
}
fn entry(endpoint: &str) -> Result<keyring::Entry> {
    // Linux keeps the attributes keys were first saved with.
    #[cfg(target_os = "linux")]
    let modifiers = Some(HashMap::from([("target", "default")]));
    #[cfg(not(target_os = "linux"))]
    let modifiers: Option<HashMap<&str, &str>> = None;
    store()?
        .build(
            // The name keys were first saved under; changing it would lose them.
            "so.notype.linux",
            endpoint,
            modifiers.as_ref(),
        )
        .map_err(|_| Error::Secret)
}
pub fn load(endpoint: &str) -> Result<String> {
    match entry(endpoint)?.get_password() {
        Ok(s) => Ok(s),
        Err(keyring::Error::NoEntry) => Ok(String::new()),
        Err(_) => Err(Error::Secret),
    }
}
pub fn save(endpoint: &str, key: &str) -> Result<()> {
    entry(endpoint)?
        .set_password(key)
        .map_err(|_| Error::Secret)
}
pub fn delete(endpoint: &str) -> Result<()> {
    match entry(endpoint)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(Error::Secret),
    }
}
