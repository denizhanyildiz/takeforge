//! SQLite behind an async-safe wrapper (ADR-0011 §3).
//!
//! **Owns:** opening the database, forward-only migrations, and the typed accessors for the
//! response cache, the token ledger and run records.
//! **Invariants:** every query runs on `spawn_blocking`, never on the async runtime; a database
//! written by a newer app is refused and left untouched; the cache stays under its size and age
//! caps; one connection, held only while the [`Store`] value lives.

mod cache;
mod ledger;
mod migrations;
mod runs;

pub use cache::{CacheCaps, CacheEntry};
pub use ledger::{DayUse, LedgerRow, ProviderUse, RunTotals, RunUse, StepUse};
pub use runs::{RunRecord, StepRecord};

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::Connection;
use thiserror::Error;

/// Errors from the database layer.
#[derive(Debug, Error)]
pub enum StoreError {
    /// SQLite reported a failure.
    #[error("database error: {0}")]
    Sqlite(String),
    /// The database file was written by a newer Takeforge.
    #[error("this data was made by a newer Takeforge (format {found}, this one reads up to {supported}); update the app")]
    NewerDatabase {
        /// Version found in the file.
        found: u32,
        /// Highest version this build understands.
        supported: u32,
    },
    /// The folder of the database could not be created.
    #[error("cannot create the data folder: {0}")]
    Io(String),
    /// The blocking task was cancelled or panicked.
    #[error("database task failed: {0}")]
    Task(String),
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e.to_string())
    }
}

/// Handle to the Takeforge database. Cheap to clone; all clones share one connection.
#[derive(Clone)]
pub struct Store {
    conn: Arc<Mutex<Connection>>,
}

/// Ledger rows older than this are pruned at open (24 months, ADR-0011 §3).
const LEDGER_KEEP_SECS: i64 = 60 * 60 * 24 * 730;

pub(crate) fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

impl Store {
    /// Open (creating and migrating if needed) the database at `path`, then apply the cache caps
    /// and prune the old ledger.
    pub async fn open(path: impl AsRef<Path>, caps: CacheCaps) -> Result<Self, StoreError> {
        let path = path.as_ref().to_owned();
        let store = tokio::task::spawn_blocking(move || {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| StoreError::Io(e.to_string()))?;
            }
            Self::from_connection(Connection::open(&path)?)
        })
        .await
        .map_err(|e| StoreError::Task(e.to_string()))??;
        store.maintain(caps).await?;
        Ok(store)
    }

    /// A throw-away in-memory database (tests, previews).
    pub async fn open_in_memory() -> Result<Self, StoreError> {
        tokio::task::spawn_blocking(|| Self::from_connection(Connection::open_in_memory()?))
            .await
            .map_err(|e| StoreError::Task(e.to_string()))?
    }

    fn from_connection(mut conn: Connection) -> Result<Self, StoreError> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrations::migrate(&mut conn)?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Evict over-cap cache entries and prune the old ledger. Run at open and after big writes.
    pub async fn maintain(&self, caps: CacheCaps) -> Result<(), StoreError> {
        let now = now_secs();
        self.run(move |c| {
            cache::evict(c, caps, now)?;
            ledger::prune(c, now - LEDGER_KEEP_SECS)
        })
        .await
    }

    /// Run `f` on the blocking pool with the connection locked.
    pub(crate) async fn run<T, F>(&self, f: F) -> Result<T, StoreError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T, StoreError> + Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut guard = conn
                .lock()
                .map_err(|_| StoreError::Sqlite("poisoned lock".into()))?;
            f(&mut guard)
        })
        .await
        .map_err(|e| StoreError::Task(e.to_string()))?
    }
}
