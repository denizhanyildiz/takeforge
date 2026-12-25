//! Usage meter (TF-00068): what the token ledger says, per model and per recent run.
//!
//! **Owns:** reading the ledger for the Models screen. **Never:** writes the ledger (the metered
//! provider layer does) or guesses a price: a call with an unknown price adds nothing to cost.
//! **Invariants:** read only; opened when the page asks, never on a timer.

use serde::Serialize;
use takeforge_store::{CacheCaps, Store};
use tauri::Manager;

/// Recent runs shown.
const RECENT: u32 = 8;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUse {
    provider: String,
    model: String,
    tokens: u64,
    calls: u64,
    /// US dollars; `None` when no call had a known price (own-plan and local routes).
    cost_usd: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunUseDto {
    run: String,
    tokens: u64,
    cache_hits: u64,
    /// Known cost; `None` when no model of the run has a price.
    cost_usd: Option<f64>,
    at: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageView {
    models: Vec<ModelUse>,
    runs: Vec<RunUseDto>,
}

#[allow(clippy::cast_precision_loss)] // micro-dollars far below 2^53
fn dollars(micro: u64) -> Option<f64> {
    (micro > 0).then_some(micro as f64 / 1_000_000.0)
}

/// Totals per model and the latest runs, from the ledger.
#[tauri::command]
pub async fn usage_get(app: tauri::AppHandle) -> Result<UsageView, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    if !data.join("takeforge.db").exists() {
        return Ok(UsageView {
            models: vec![],
            runs: vec![],
        });
    }
    let store = Store::open(data.join("takeforge.db"), CacheCaps::default())
        .await
        .map_err(|e| format!("Could not open the run history: {e}"))?;
    let by = store
        .ledger_by_provider()
        .await
        .map_err(|e| e.to_string())?;
    let runs = store
        .ledger_recent_runs(RECENT)
        .await
        .map_err(|e| e.to_string())?;
    Ok(UsageView {
        models: by
            .into_iter()
            .map(|m| ModelUse {
                provider: m.provider,
                model: m.model,
                tokens: m.tokens,
                calls: m.calls,
                cost_usd: dollars(m.cost_micro_usd),
            })
            .collect(),
        runs: runs
            .into_iter()
            .map(|r| RunUseDto {
                run: r.run_id,
                tokens: r.tokens,
                cache_hits: r.cache_hits,
                cost_usd: dollars(r.cost_micro_usd),
                at: r.last_at,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::dollars;

    #[test]
    fn unknown_price_is_none_not_zero() {
        assert_eq!(dollars(0), None);
        assert_eq!(dollars(2_500_000), Some(2.5));
    }
}
