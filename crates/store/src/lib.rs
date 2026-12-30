//! # takeforge-store
//!
//! Everything Takeforge keeps on disk: projects, runs, the response cache, the token ledger
//! (SQLite) and secrets (OS keychain: macOS Keychain / Windows Credential Manager).
//!
//! **Owns:** persistence and secret access.
//! **Never:** writes a secret to a file or log, blocks the async runtime with disk I/O, or lets a
//! cache grow without a size/TTL cap (PERFORMANCE.md rule 4).

pub mod db;
pub mod secrets;

pub use db::{
    CacheCaps, CacheEntry, DayUse, LedgerRow, ProviderUse, RunRecord, RunTotals, RunUse,
    StepRecord, StepUse, Store, StoreError,
};
pub use secrets::{KeychainSecretStore, MemorySecretStore, SecretError, SecretStore};
