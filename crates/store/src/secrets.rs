//! Secret storage abstraction.
//!
//! [`KeychainSecretStore`] wraps the OS keychain (macOS Keychain / Windows Credential Manager) and
//! is the only production store. [`MemorySecretStore`] exists for tests only.
//! **Invariant:** a secret value is never written to a file or a log; [`Secret`] has no readable
//! `Debug`/`Display`, and error messages never contain a value.

use std::collections::HashMap;
use std::sync::Mutex;

use thiserror::Error;

/// Errors from a secret backend.
#[derive(Debug, Error)]
pub enum SecretError {
    /// The OS keychain refused or failed.
    #[error("secret backend error: {0}")]
    Backend(String),
}

/// Where API keys and MCP server tokens live. Keys are named like `provider/anthropic`.
pub trait SecretStore: Send + Sync {
    /// Read a secret, if set.
    fn get(&self, name: &str) -> Result<Option<String>, SecretError>;
    /// Create or replace a secret.
    fn set(&self, name: &str, value: &str) -> Result<(), SecretError>;
    /// Remove a secret; removing a missing secret is not an error.
    fn delete(&self, name: &str) -> Result<(), SecretError>;
}

/// A secret value that cannot leak through `{:?}` or `{}`; call [`Secret::expose`] only where the
/// value is sent to its owner (e.g. an `Authorization` header).
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wrap a value.
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The raw value. Never log it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// The OS keychain. Entries are filed under one service name so they are easy to find (and remove)
/// in Keychain Access / Credential Manager.
#[derive(Debug, Clone)]
pub struct KeychainSecretStore {
    service: String,
}

impl KeychainSecretStore {
    /// The store the app uses.
    pub fn new() -> Self {
        Self::with_service("app.takeforge.desktop")
    }

    /// A store under another service name (tests use their own so they never touch real keys).
    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, name: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(&self.service, name).map_err(map_err)
    }
}

impl Default for KeychainSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

/// Map a keychain error without ever echoing a value (keyring errors carry none, but the text is
/// still reduced to its kind plus the platform's own words).
fn map_err(e: keyring::Error) -> SecretError {
    SecretError::Backend(e.to_string())
}

impl SecretStore for KeychainSecretStore {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        match self.entry(name)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.entry(name)?.set_password(value).map_err(map_err)
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}

/// In-memory store for tests.
#[derive(Debug, Default)]
pub struct MemorySecretStore {
    inner: Mutex<HashMap<String, String>>,
}

impl MemorySecretStore {
    fn map(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, String>>, SecretError> {
        self.inner
            .lock()
            .map_err(|_| SecretError::Backend("poisoned lock".into()))
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, name: &str) -> Result<Option<String>, SecretError> {
        Ok(self.map()?.get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> Result<(), SecretError> {
        self.map()?.insert(name.to_owned(), value.to_owned());
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        self.map()?.remove(name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_debug_never_shows_the_value() {
        let s = Secret::new("sk-very-secret");
        assert!(!format!("{s:?}").contains("sk-very-secret"));
        assert_eq!(s.expose(), "sk-very-secret");
    }

    /// Real keychain round trip. Ignored by default: CI and headless sessions may have no
    /// unlocked keychain. Run locally with `cargo test -p takeforge-store -- --ignored`.
    #[test]
    #[ignore = "touches the real OS keychain"]
    fn keychain_set_get_replace_delete() {
        let s = KeychainSecretStore::with_service("app.takeforge.test");
        let name = format!("provider/test-{}", std::process::id());
        assert_eq!(s.get(&name).expect("get empty"), None);
        s.set(&name, "one").expect("set");
        s.set(&name, "two").expect("replace");
        assert_eq!(s.get(&name).expect("get").as_deref(), Some("two"));
        s.delete(&name).expect("delete");
        assert_eq!(s.get(&name).expect("gone"), None);
        s.delete(&name).expect("deleting a missing secret is fine");
    }

    #[test]
    fn set_get_delete() {
        let s = MemorySecretStore::default();
        s.set("provider/anthropic", "sk-test").expect("set");
        assert_eq!(
            s.get("provider/anthropic").expect("get").as_deref(),
            Some("sk-test")
        );
        s.delete("provider/anthropic").expect("delete");
        assert_eq!(s.get("provider/anthropic").expect("get"), None);
    }
}
