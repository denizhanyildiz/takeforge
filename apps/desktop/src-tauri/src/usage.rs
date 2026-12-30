//! Usage meter (TF-00068, TF-00200, TF-00204): what the token ledger says, per model, per recent
//! run, per video and for the dashboard, and the rows of the calls made outside a run of the text steps.
//!
//! **Owns:** reading the ledger for the screens; [`record`] for ideas, drawings, the chat and the
//! small model (the metered provider layer writes the rest). **Never:** guesses a price: a call
//! with an unknown price adds nothing to cost; fails a call because it could not be counted.
//! **Invariants:** opened when needed, never on a timer. The signed-in tools do not tell their
//! token counts, so theirs are [`estimate`]s and the screens say "approximate".

use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use serde_json::json;
use takeforge_providers::Usage;
use takeforge_store::{CacheCaps, LedgerRow, StepUse, Store};
use tauri::{Emitter, Manager};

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

/// Ideas asked for on the New video screen, before the video exists.
pub(crate) const IDEAS_RUN: &str = "call:ideas";

/// Tokens of a text whose real count nobody tells: 4 characters each.
pub(crate) fn estimate(text: &str) -> u32 {
    u32::try_from(text.chars().count() / 4 + 1).unwrap_or(u32::MAX)
}

/// The folder name the ledger knows a video by.
pub(crate) fn job_name(job: &Path) -> String {
    let name = job.file_name().and_then(|n| n.to_str());
    name.unwrap_or_default().to_owned()
}

/// One call outside a run of the text steps.
pub(crate) struct Call<'a> {
    /// `call:` and what it belongs to; see [`claim`].
    pub run: String,
    pub job: Option<&'a Path>,
    /// `ideas`, `drawing`, `chat` or `text_fix`.
    pub step: &'static str,
    pub provider: &'a str,
    pub model: &'a str,
    pub started: Instant,
}

/// Write a finished call to the ledger. Best effort: its answer is paid for either way.
pub(crate) async fn record(app: &tauri::AppHandle, call: Call<'_>, usage: Usage) {
    let job = call.job.map(job_name).unwrap_or_default();
    let took = u32::try_from(call.started.elapsed().as_millis()).unwrap_or(u32::MAX);
    let Ok(store) = crate::write::open_store(app).await else {
        return;
    };
    let row = LedgerRow {
        run_id: call.run,
        job,
        step_id: call.step.into(),
        provider: call.provider.into(),
        model: call.model.into(),
        input_tokens: usage.input_tokens,
        cached_input_tokens: usage.cached_input_tokens,
        output_tokens: usage.output_tokens,
        cost_micro_usd: None,
        cache_hit: false,
        duration_ms: Some(took),
    };
    if store.ledger_record(row).await.is_ok() {
        changed(app);
    }
}

/// The calls of `run` made before there was a video count for `job`, the video they led to.
pub(crate) async fn claim(app: &tauri::AppHandle, run: &str, job: &Path) {
    if let Ok(store) = crate::write::open_store(app).await {
        if store.ledger_claim(run, &job_name(job)).await.is_ok() {
            changed(app);
        }
    }
}

/// Tell the screens that the numbers moved.
pub(crate) fn changed(app: &tauri::AppHandle) {
    let _ = app.emit("usage-changed", json!({}));
}

/// The kind of work a ledger step is, as the screen names it.
fn kind_of(step: &str) -> &str {
    match step {
        "draft" | "repair" => "writing",
        "review" | "verify" | "verify_again" => "checking",
        other => other,
    }
}

/// One line of a video's breakdown.
#[derive(Serialize, Debug, PartialEq)]
pub struct PartUse {
    kind: String,
    tokens: u64,
    calls: u64,
    ms: u64,
}

/// Steps summed per kind, most tokens first.
fn parts_of(steps: Vec<StepUse>) -> Vec<PartUse> {
    let mut parts: Vec<PartUse> = Vec::new();
    for s in steps {
        let kind = kind_of(&s.step_id);
        match parts.iter_mut().find(|p| p.kind == kind) {
            Some(p) => {
                p.tokens += s.tokens;
                p.calls += s.calls;
                p.ms += s.duration_ms;
            }
            None => parts.push(PartUse {
                kind: kind.to_owned(),
                tokens: s.tokens,
                calls: s.calls,
                ms: s.duration_ms,
            }),
        }
    }
    parts.sort_by_key(|p| std::cmp::Reverse(p.tokens));
    parts
}

/// What a video has used so far, per kind of work.
#[tauri::command]
pub async fn usage_video(
    app: tauri::AppHandle,
    job: std::path::PathBuf,
) -> Result<Vec<PartUse>, String> {
    let store = crate::write::open_store(&app).await?;
    let steps = store.ledger_by_step(&job_name(&job)).await;
    Ok(parts_of(steps.map_err(|e| e.to_string())?))
}

/// What one kind of work used for one video on one day.
#[derive(Serialize)]
pub struct DayPart {
    /// Folder name of the video; empty for calls that led to none.
    job: String,
    /// `YYYY-MM-DD`, local.
    day: String,
    #[serde(flatten)]
    part: PartUse,
}

/// Everything the ledger has, for the dashboard to sum by channel, library, video, step and day.
#[tauri::command]
pub async fn usage_report(app: tauri::AppHandle) -> Result<Vec<DayPart>, String> {
    let store = crate::write::open_store(&app).await?;
    let days = store.ledger_by_day().await.map_err(|e| e.to_string())?;
    Ok(days
        .into_iter()
        .map(|d| DayPart {
            job: d.job,
            day: d.day,
            part: PartUse {
                kind: kind_of(&d.step.step_id).to_owned(),
                tokens: d.step.tokens,
                calls: d.step.calls,
                ms: d.step.duration_ms,
            },
        })
        .collect())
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
    use super::{dollars, parts_of, StepUse};

    #[test]
    fn the_steps_of_a_run_are_shown_as_writing_and_checking() {
        let step = |id: &str, tokens| StepUse {
            step_id: id.into(),
            tokens,
            calls: 1,
            duration_ms: 10,
        };
        let parts = parts_of(vec![
            step("chat", 5),
            step("draft", 10),
            step("verify", 3),
            step("repair", 20),
        ]);
        let shown: Vec<_> = parts
            .iter()
            .map(|p| (p.kind.as_str(), p.tokens, p.calls, p.ms))
            .collect();
        assert_eq!(
            shown,
            [
                ("writing", 30, 2, 20),
                ("chat", 5, 1, 10),
                ("checking", 3, 1, 10)
            ]
        );
    }

    #[test]
    fn unknown_price_is_none_not_zero() {
        assert_eq!(dollars(0), None);
        assert_eq!(dollars(2_500_000), Some(2.5));
    }
}
