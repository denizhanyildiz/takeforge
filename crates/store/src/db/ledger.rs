//! Token ledger (ADR-0011 §3): one row per model call or cache hit.

use rusqlite::{params, Connection};

use super::{now_secs, Store, StoreError};

/// One ledger row to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerRow {
    /// Run the call belongs to.
    pub run_id: String,
    /// Step that made it.
    pub step_id: String,
    /// Provider id (`anthropic`, `local:ollama`, ...).
    pub provider: String,
    /// Model id.
    pub model: String,
    /// Uncached input tokens.
    pub input_tokens: u32,
    /// Input tokens served from the provider's cache.
    pub cached_input_tokens: u32,
    /// Generated tokens.
    pub output_tokens: u32,
    /// Cost in millionths of a US dollar; `None` when the model's price is unknown.
    pub cost_micro_usd: Option<u64>,
    /// Whether the reply came from the response cache (then all token fields are 0).
    pub cache_hit: bool,
}

/// Sums for one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RunTotals {
    /// Uncached input tokens.
    pub input_tokens: u64,
    /// Cached input tokens.
    pub cached_input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Known cost; calls with an unknown price add nothing.
    pub cost_micro_usd: u64,
    /// Calls answered from the response cache.
    pub cache_hits: u64,
}

impl Store {
    /// Append a ledger row.
    pub async fn ledger_record(&self, row: LedgerRow) -> Result<(), StoreError> {
        let now = now_secs();
        self.run(move |c| {
            c.execute(
                "INSERT INTO ledger
                 (run_id, step_id, provider, model, input_tokens, cached_input_tokens,
                  output_tokens, cost_micro_usd, cache_hit, at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    row.run_id,
                    row.step_id,
                    row.provider,
                    row.model,
                    row.input_tokens,
                    row.cached_input_tokens,
                    row.output_tokens,
                    row.cost_micro_usd
                        .map(|n| i64::try_from(n).unwrap_or(i64::MAX)),
                    row.cache_hit,
                    now,
                ],
            )?;
            Ok(())
        })
        .await
    }

    /// Totals for one run.
    pub async fn ledger_totals(&self, run_id: &str) -> Result<RunTotals, StoreError> {
        let run_id = run_id.to_owned();
        self.run(move |c| {
            let t = c.query_row(
                "SELECT COALESCE(SUM(input_tokens),0), COALESCE(SUM(cached_input_tokens),0),
                        COALESCE(SUM(output_tokens),0), COALESCE(SUM(cost_micro_usd),0),
                        COALESCE(SUM(cache_hit),0)
                 FROM ledger WHERE run_id = ?1",
                [run_id],
                |r| {
                    let n = |i| r.get::<_, i64>(i).map(|v| u64::try_from(v).unwrap_or(0));
                    Ok(RunTotals {
                        input_tokens: n(0)?,
                        cached_input_tokens: n(1)?,
                        output_tokens: n(2)?,
                        cost_micro_usd: n(3)?,
                        cache_hits: n(4)?,
                    })
                },
            )?;
            Ok(t)
        })
        .await
    }
}

/// Delete rows recorded before `cutoff` (unix seconds).
pub(super) fn prune(c: &mut Connection, cutoff: i64) -> Result<(), StoreError> {
    c.execute("DELETE FROM ledger WHERE at < ?1", [cutoff])?;
    Ok(())
}
