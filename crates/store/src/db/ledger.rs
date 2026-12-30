//! Token ledger (ADR-0011 §3): one row per model call or cache hit.

use rusqlite::{params, Connection};

use super::{now_secs, Store, StoreError};

/// One ledger row to record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LedgerRow {
    /// Run the call belongs to; a call outside a run of the text steps starts with `call:`.
    pub run_id: String,
    /// Folder name of the video it was for; empty when there is none (yet).
    pub job: String,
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
    /// How long the call took; `None` when nothing was asked.
    pub duration_ms: Option<u32>,
}

/// What one step used for one video, over all its runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepUse {
    /// Step id.
    pub step_id: String,
    /// All tokens (input, cached input, output).
    pub tokens: u64,
    /// Calls that reached a provider.
    pub calls: u64,
    /// Measured time of those calls, in milliseconds.
    pub duration_ms: u64,
}

/// What one step used for one video on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayUse {
    /// Folder name of the video; empty for calls that led to none.
    pub job: String,
    /// `YYYY-MM-DD`, in the computer's time zone.
    pub day: String,
    /// The step and its sums.
    pub step: StepUse,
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

/// Use of one provider and model, summed over the kept ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderUse {
    /// Provider id.
    pub provider: String,
    /// Model id.
    pub model: String,
    /// All tokens (input, cached input, output).
    pub tokens: u64,
    /// Known cost in millionths of a US dollar.
    pub cost_micro_usd: u64,
    /// Calls that reached the provider (cache hits are not counted).
    pub calls: u64,
}

/// One run's totals with its last activity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunUse {
    /// Run id.
    pub run_id: String,
    /// All tokens.
    pub tokens: u64,
    /// Known cost in millionths of a US dollar.
    pub cost_micro_usd: u64,
    /// Calls answered from the cache.
    pub cache_hits: u64,
    /// Unix seconds of the run's last ledger row.
    pub last_at: i64,
}

impl Store {
    /// Use per provider and model, most tokens first.
    pub async fn ledger_by_provider(&self) -> Result<Vec<ProviderUse>, StoreError> {
        self.run(|c| {
            let mut st = c.prepare(
                "SELECT provider, model,
                        SUM(input_tokens + cached_input_tokens + output_tokens) AS t,
                        COALESCE(SUM(cost_micro_usd),0), SUM(1 - cache_hit)
                 FROM ledger GROUP BY provider, model ORDER BY t DESC",
            )?;
            let rows = st.query_map([], |r| {
                let n = |i| r.get::<_, i64>(i).map(|v| u64::try_from(v).unwrap_or(0));
                Ok(ProviderUse {
                    provider: r.get(0)?,
                    model: r.get(1)?,
                    tokens: n(2)?,
                    cost_micro_usd: n(3)?,
                    calls: n(4)?,
                })
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await
    }

    /// The `limit` most recent runs.
    pub async fn ledger_recent_runs(&self, limit: u32) -> Result<Vec<RunUse>, StoreError> {
        self.run(move |c| {
            let mut st = c.prepare(
                "SELECT run_id, SUM(input_tokens + cached_input_tokens + output_tokens),
                        COALESCE(SUM(cost_micro_usd),0), SUM(cache_hit), MAX(at) AS last
                 FROM ledger WHERE run_id NOT LIKE 'call:%'
                 GROUP BY run_id ORDER BY last DESC, MAX(id) DESC LIMIT ?1",
            )?;
            let rows = st.query_map([limit], |r| {
                let n = |i| r.get::<_, i64>(i).map(|v| u64::try_from(v).unwrap_or(0));
                Ok(RunUse {
                    run_id: r.get(0)?,
                    tokens: n(1)?,
                    cost_micro_usd: n(2)?,
                    cache_hits: n(3)?,
                    last_at: r.get(4)?,
                })
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await
    }

    /// Append a ledger row.
    pub async fn ledger_record(&self, row: LedgerRow) -> Result<(), StoreError> {
        let now = now_secs();
        self.run(move |c| {
            c.execute(
                "INSERT INTO ledger
                 (run_id, step_id, provider, model, input_tokens, cached_input_tokens,
                  output_tokens, cost_micro_usd, cache_hit, at, job, duration_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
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
                    row.job,
                    row.duration_ms,
                ],
            )?;
            Ok(())
        })
        .await
    }

    /// What was used for the video `job`, per step.
    pub async fn ledger_by_step(&self, job: &str) -> Result<Vec<StepUse>, StoreError> {
        let job = job.to_owned();
        self.run(move |c| {
            let mut st = c.prepare(
                "SELECT step_id, SUM(input_tokens + cached_input_tokens + output_tokens),
                        SUM(1 - cache_hit), COALESCE(SUM(duration_ms),0)
                 FROM ledger WHERE job = ?1 GROUP BY step_id",
            )?;
            let rows = st.query_map([job], |r| {
                let n = |i| r.get::<_, i64>(i).map(|v| u64::try_from(v).unwrap_or(0));
                Ok(StepUse {
                    step_id: r.get(0)?,
                    tokens: n(1)?,
                    calls: n(2)?,
                    duration_ms: n(3)?,
                })
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await
    }

    /// The whole kept ledger per video, step and day, oldest day first.
    pub async fn ledger_by_day(&self) -> Result<Vec<DayUse>, StoreError> {
        self.run(|c| {
            let mut st = c.prepare(
                "SELECT job, date(at, 'unixepoch', 'localtime') AS day, step_id,
                        SUM(input_tokens + cached_input_tokens + output_tokens),
                        SUM(1 - cache_hit), COALESCE(SUM(duration_ms),0)
                 FROM ledger GROUP BY job, day, step_id ORDER BY day",
            )?;
            let rows = st.query_map([], |r| {
                let n = |i| r.get::<_, i64>(i).map(|v| u64::try_from(v).unwrap_or(0));
                Ok(DayUse {
                    job: r.get(0)?,
                    day: r.get(1)?,
                    step: StepUse {
                        step_id: r.get(2)?,
                        tokens: n(3)?,
                        calls: n(4)?,
                        duration_ms: n(5)?,
                    },
                })
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await
    }

    /// Give the calls of `run_id` that were for no video yet to `job`, the video they led to.
    pub async fn ledger_claim(&self, run_id: &str, job: &str) -> Result<(), StoreError> {
        let (run_id, job) = (run_id.to_owned(), job.to_owned());
        self.run(move |c| {
            c.execute(
                "UPDATE ledger SET job = ?2 WHERE run_id = ?1 AND job = ''",
                [run_id, job],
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
