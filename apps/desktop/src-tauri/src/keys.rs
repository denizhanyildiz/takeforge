//! Provider API keys in the OS keychain (TF-00054, ADR-0011 §4).
//!
//! **Owns:** the three commands behind Settings → API keys: which keys exist, save one, remove one.
//! **Invariants:** a key goes in and never comes out — no command returns it, and it is never
//! logged, put in an error message or written to a file; only the known provider ids are accepted,
//! so the UI cannot create arbitrary keychain entries. Keychain calls block, so they run on the
//! blocking pool.

use serde::Serialize;
use takeforge_store::{KeychainSecretStore, SecretStore};

/// Providers that take a key. Local servers need none.
const PROVIDERS: [&str; 3] = ["anthropic", "openai", "gemini"];

/// Whether a provider has a key saved. Never carries the key.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct KeyStatus {
    provider: &'static str,
    saved: bool,
}

/// Keychain entry name for a provider (`provider/<id>`), or an error for an unknown id.
fn secret_name(provider: &str) -> Result<String, String> {
    PROVIDERS
        .iter()
        .find(|p| **p == provider)
        .map(|p| format!("provider/{p}"))
        .ok_or_else(|| "Unknown provider.".to_owned())
}

/// Clean a pasted key: surrounding whitespace (a trailing newline from copying) is dropped; an
/// empty key, one with spaces or line breaks inside, or an absurdly long one is refused.
fn clean_key(raw: &str) -> Result<String, String> {
    let key = raw.trim();
    if key.is_empty() {
        return Err("Paste the key first.".into());
    }
    if key.chars().any(char::is_whitespace) {
        return Err("That does not look like one key: it contains spaces or line breaks.".into());
    }
    if key.len() > 512 {
        return Err("That is too long to be an API key.".into());
    }
    Ok(key.to_owned())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce(KeychainSecretStore) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(KeychainSecretStore::new()))
        .await
        .map_err(|e| format!("The keychain task failed: {e}"))?
}

fn keychain_error(e: impl std::fmt::Display) -> String {
    format!("The system keychain refused: {e}. Unlock it and try again.")
}

/// A saved key, for building a provider adapter. The caller must not log or return it.
pub(crate) async fn read_key(provider: &str) -> Result<Option<String>, String> {
    let name = secret_name(provider)?;
    blocking(move |store| store.get(&name).map_err(keychain_error)).await
}

/// Which providers have a key saved.
#[tauri::command]
pub async fn key_status() -> Result<Vec<KeyStatus>, String> {
    blocking(|store| {
        PROVIDERS
            .iter()
            .map(|p| {
                let saved = store
                    .get(&format!("provider/{p}"))
                    .map_err(keychain_error)?
                    .is_some();
                Ok(KeyStatus { provider: p, saved })
            })
            .collect()
    })
    .await
}

/// Save (or replace) a provider's key.
#[tauri::command]
pub async fn key_set(provider: String, key: String) -> Result<(), String> {
    let name = secret_name(&provider)?;
    let key = clean_key(&key)?;
    blocking(move |store| store.set(&name, &key).map_err(keychain_error)).await
}

/// Remove a provider's key; removing a missing key is not an error.
#[tauri::command]
pub async fn key_remove(provider: String) -> Result<(), String> {
    let name = secret_name(&provider)?;
    blocking(move |store| store.delete(&name).map_err(keychain_error)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_providers_get_an_entry() {
        assert_eq!(
            secret_name("anthropic").as_deref(),
            Ok("provider/anthropic")
        );
        assert!(secret_name("../etc").is_err());
        assert!(secret_name("local:ollama").is_err());
    }

    #[test]
    fn pasted_keys_are_cleaned_or_refused() {
        assert_eq!(clean_key("  sk-abc\n").as_deref(), Ok("sk-abc"));
        assert!(clean_key("   ").is_err());
        assert!(clean_key("sk-abc def").is_err());
        assert!(clean_key("sk-abc\nsk-def").is_err());
        assert!(clean_key(&"x".repeat(513)).is_err());
    }

    #[test]
    fn refusals_never_echo_the_key() {
        let err = clean_key("secret value with spaces").expect_err("spaces are refused");
        assert!(!err.contains("secret"));
    }
}
