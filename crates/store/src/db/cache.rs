//! Response cache (ADR-0011 §2, §3): replies keyed by the caller's hash, capped by size and age.

use rusqlite::{params, Connection, OptionalExtension};

use super::{now_secs, Store, StoreError};

/// Size and age limits for the cache (PERFORMANCE rule 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheCaps {
    /// Total response bytes kept; least-recently-used entries go first.
    pub max_bytes: u64,
    /// Entries not used for this many seconds are dropped.
    pub max_age_secs: i64,
}

impl Default for CacheCaps {
    fn default() -> Self {
        Self {
            max_bytes: 50 * 1024 * 1024,
            max_age_secs: 90 * 24 * 60 * 60,
        }
    }
}

/// One cached model reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    /// Step that produced it.
    pub step_id: String,
    /// Model that produced it.
    pub model: String,
    /// The reply text (JSON text when a schema was used).
    pub response: String,
    /// Input tokens the original call cost.
    pub tokens_in: u32,
    /// Output tokens the original call cost.
    pub tokens_out: u32,
}

impl Store {
    /// Look up a reply and mark it as just used. A miss is `None`.
    pub async fn cache_get(&self, key: &str) -> Result<Option<CacheEntry>, StoreError> {
        let key = key.to_owned();
        let now = now_secs();
        self.run(move |c| {
            let hit = c
                .query_row(
                    "SELECT step_id, model, response, tokens_in, tokens_out FROM cache WHERE key = ?1",
                    [&key],
                    |r| {
                        Ok(CacheEntry {
                            step_id: r.get(0)?,
                            model: r.get(1)?,
                            response: r.get(2)?,
                            tokens_in: r.get(3)?,
                            tokens_out: r.get(4)?,
                        })
                    },
                )
                .optional()?;
            if hit.is_some() {
                c.execute(
                    "UPDATE cache SET last_used_at = ?2 WHERE key = ?1",
                    params![key, now],
                )?;
            }
            Ok(hit)
        })
        .await
    }

    /// Store (or replace) a reply, then enforce `caps`.
    pub async fn cache_put(
        &self,
        key: &str,
        entry: CacheEntry,
        caps: CacheCaps,
    ) -> Result<(), StoreError> {
        let key = key.to_owned();
        let now = now_secs();
        self.run(move |c| {
            c.execute(
                "INSERT OR REPLACE INTO cache
                 (key, step_id, model, response, tokens_in, tokens_out, created_at, last_used_at, bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?8)",
                params![
                    key,
                    entry.step_id,
                    entry.model,
                    entry.response,
                    entry.tokens_in,
                    entry.tokens_out,
                    now,
                    i64::try_from(entry.response.len()).unwrap_or(i64::MAX),
                ],
            )?;
            evict(c, caps, now)
        })
        .await
    }

    /// Remove one entry (the "Run again" action).
    pub async fn cache_remove(&self, key: &str) -> Result<(), StoreError> {
        let key = key.to_owned();
        self.run(move |c| {
            c.execute("DELETE FROM cache WHERE key = ?1", [key])?;
            Ok(())
        })
        .await
    }

    /// Total response bytes currently cached.
    pub async fn cache_bytes(&self) -> Result<u64, StoreError> {
        self.run(|c| {
            let n: i64 = c.query_row("SELECT COALESCE(SUM(bytes), 0) FROM cache", [], |r| {
                r.get(0)
            })?;
            Ok(u64::try_from(n).unwrap_or(0))
        })
        .await
    }
}

/// Drop entries past the age cap, then least-recently-used ones until under the size cap.
pub(super) fn evict(c: &mut Connection, caps: CacheCaps, now: i64) -> Result<(), StoreError> {
    c.execute(
        "DELETE FROM cache WHERE last_used_at < ?1",
        [now - caps.max_age_secs],
    )?;
    let mut total: i64 = c.query_row("SELECT COALESCE(SUM(bytes), 0) FROM cache", [], |r| {
        r.get(0)
    })?;
    let limit = i64::try_from(caps.max_bytes).unwrap_or(i64::MAX);
    if total <= limit {
        return Ok(());
    }
    let victims: Vec<(String, i64)> = {
        let mut stmt =
            c.prepare("SELECT key, bytes FROM cache ORDER BY last_used_at ASC, rowid ASC")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (key, bytes) in victims {
        if total <= limit {
            break;
        }
        c.execute("DELETE FROM cache WHERE key = ?1", [key])?;
        total -= bytes;
    }
    Ok(())
}
