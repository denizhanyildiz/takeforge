//! Forward-only numbered migrations, tracked in `PRAGMA user_version`.
//!
//! Each migration runs in its own transaction together with the version bump, so a crash leaves
//! the database at the previous version. Never edit an applied migration: add a new one.

use rusqlite::Connection;

use super::StoreError;

const MIGRATIONS: &[&str] = &[
    // 1: cache, ledger, runs
    "CREATE TABLE cache (
        key TEXT PRIMARY KEY,
        step_id TEXT NOT NULL,
        model TEXT NOT NULL,
        response TEXT NOT NULL,
        tokens_in INTEGER NOT NULL,
        tokens_out INTEGER NOT NULL,
        created_at INTEGER NOT NULL,
        last_used_at INTEGER NOT NULL,
        bytes INTEGER NOT NULL
    );
    CREATE INDEX cache_last_used ON cache(last_used_at);
    CREATE TABLE ledger (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        run_id TEXT NOT NULL,
        step_id TEXT NOT NULL,
        provider TEXT NOT NULL,
        model TEXT NOT NULL,
        input_tokens INTEGER NOT NULL,
        cached_input_tokens INTEGER NOT NULL,
        output_tokens INTEGER NOT NULL,
        cost_micro_usd INTEGER,
        cache_hit INTEGER NOT NULL,
        at INTEGER NOT NULL
    );
    CREATE INDEX ledger_run ON ledger(run_id);
    CREATE INDEX ledger_at ON ledger(at);
    CREATE TABLE runs (
        run_id TEXT PRIMARY KEY,
        project TEXT NOT NULL,
        topic TEXT NOT NULL,
        status TEXT NOT NULL,
        started_at INTEGER NOT NULL,
        finished_at INTEGER
    );
    CREATE TABLE run_steps (
        run_id TEXT NOT NULL REFERENCES runs(run_id) ON DELETE CASCADE,
        step_id TEXT NOT NULL,
        input_hash TEXT NOT NULL,
        output TEXT,
        status TEXT NOT NULL,
        error TEXT,
        PRIMARY KEY (run_id, step_id)
    );",
    // 2: which video a call was for, and how long it took (NULL = not measured). A run id is the
    // video's folder name, `-`, and a time, so the rows there are already can be told apart.
    "ALTER TABLE ledger ADD COLUMN job TEXT NOT NULL DEFAULT '';
    ALTER TABLE ledger ADD COLUMN duration_ms INTEGER;
    UPDATE ledger SET job = substr(rtrim(run_id, '0123456789'), 1,
        max(length(rtrim(run_id, '0123456789')) - 1, 0));
    CREATE INDEX ledger_job ON ledger(job);",
];

/// Highest schema version this build understands.
pub fn supported_version() -> u32 {
    u32::try_from(MIGRATIONS.len()).unwrap_or(u32::MAX)
}

/// Bring `conn` up to the latest version, or refuse if it is newer than this build.
pub fn migrate(conn: &mut Connection) -> Result<(), StoreError> {
    let found: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let supported = supported_version();
    if found > supported {
        return Err(StoreError::NewerDatabase { found, supported });
    }
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i + 1)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn rows_from_before_version_2_find_their_video_by_the_run_id() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch(MIGRATIONS[0]).unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
        c.execute(
            "INSERT INTO ledger (run_id, step_id, provider, model, input_tokens,
                cached_input_tokens, output_tokens, cache_hit, at)
             VALUES ('20261224-1000_top-10-1782000000', 'draft', 'p', 'm', 1, 0, 1, 0, 5)",
            [],
        )
        .unwrap();
        migrate(&mut c).unwrap();
        let job: String = c
            .query_row("SELECT job FROM ledger", [], |r| r.get(0))
            .unwrap();
        assert_eq!(job, "20261224-1000_top-10");
    }
}
