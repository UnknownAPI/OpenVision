//! Provider keys (ADR 0088): kept in the platform's credential store under
//! a name the configuration refers to; never in a workflow, project file,
//! conversation, log or report, and never sent to a model.

use std::fmt;

/// A key. Its `Debug` and `Display` never show it.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value, for the one place that sends it: the provider's
    /// authorization header.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("…")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CredentialError {
    #[error("no key is stored under `{0}`")]
    Missing(String),
    #[error("the credential store refused: {0}")]
    Store(String),
}

/// Where keys are kept.
pub trait CredentialStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Secret, CredentialError>;
    fn set(&self, name: &str, secret: &Secret) -> Result<(), CredentialError>;
    fn delete(&self, name: &str) -> Result<(), CredentialError>;
}

/// Keys in memory, for tests.
#[derive(Default)]
pub struct MemoryStore(std::sync::Mutex<std::collections::BTreeMap<String, Secret>>);

impl CredentialStore for MemoryStore {
    fn get(&self, name: &str) -> Result<Secret, CredentialError> {
        let keys = self
            .0
            .lock()
            .map_err(|_| CredentialError::Store("poisoned".into()))?;
        keys.get(name)
            .cloned()
            .ok_or_else(|| CredentialError::Missing(name.to_owned()))
    }
    fn set(&self, name: &str, secret: &Secret) -> Result<(), CredentialError> {
        self.0
            .lock()
            .map_err(|_| CredentialError::Store("poisoned".into()))?
            .insert(name.to_owned(), secret.clone());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), CredentialError> {
        self.0
            .lock()
            .map_err(|_| CredentialError::Store("poisoned".into()))?
            .remove(name);
        Ok(())
    }
}

/// The platform's store: Windows Credential Manager, macOS Keychain,
/// Secret Service.
#[cfg(feature = "keyring")]
pub struct PlatformStore {
    service: String,
}

#[cfg(feature = "keyring")]
impl PlatformStore {
    /// Keys of `service` (OpenVision uses `openvision`).
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, name: &str) -> Result<keyring::Entry, CredentialError> {
        keyring::Entry::new(&self.service, name).map_err(|e| CredentialError::Store(e.to_string()))
    }
}

#[cfg(feature = "keyring")]
impl CredentialStore for PlatformStore {
    fn get(&self, name: &str) -> Result<Secret, CredentialError> {
        match self.entry(name)?.get_password() {
            Ok(value) => Ok(Secret::new(value)),
            Err(keyring::Error::NoEntry) => Err(CredentialError::Missing(name.to_owned())),
            Err(e) => Err(CredentialError::Store(e.to_string())),
        }
    }
    fn set(&self, name: &str, secret: &Secret) -> Result<(), CredentialError> {
        self.entry(name)?
            .set_password(secret.expose())
            .map_err(|e| CredentialError::Store(e.to_string()))
    }
    fn delete(&self, name: &str) -> Result<(), CredentialError> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(CredentialError::Store(e.to_string())),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_never_prints() {
        let s = Secret::new("sk-sentinel-123");
        assert!(!format!("{s:?} {s}").contains("sentinel"));
        let store = MemoryStore::default();
        store.set("k", &s).unwrap();
        assert_eq!(store.get("k").unwrap().expose(), "sk-sentinel-123");
        store.delete("k").unwrap();
        assert!(matches!(store.get("k"), Err(CredentialError::Missing(_))));
    }
}
