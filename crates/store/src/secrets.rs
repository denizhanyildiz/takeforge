//! Secret storage abstraction.
//!
//! The production implementation (M1) wraps the OS keychain. [`MemorySecretStore`] exists for
//! tests only and is never used in release builds.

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
