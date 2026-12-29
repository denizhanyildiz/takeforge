//! "Write the scenario" (TF-00067): runs the native text engine for a job with the models the
//! user chose in Settings → Models, and saves the draft as the job's `scenario.json`.
//!
//! **Owns:** building the providers a run needs from `project.toml` and the saved keys, one
//! engine run per click, progress events, and the Stop button.
//! **Never:** reads a key except to open a provider, writes anything but `scenario.json` (through
//! the same save as the paste route), the reviewer's edits beside it and the run's own database,
//! or keeps a task after the run.
//! **Invariants:** a run stops at the cast approval (the Review → Cast screen owns that); a Stop
//! drops the run, which kills a CLI's process with its children; the same click twice cannot run
//! two writes at once.

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use takeforge_core::{ProviderSet, ReviewPolicy, Role, RunRequest, TextEngine};
use takeforge_providers::{anthropic, gemini, local, openai, LlmProvider};
use takeforge_store::{CacheCaps, Store};
use tauri::{Emitter, Manager, State};
use tokio::task::AbortHandle;

use crate::usage::{self, job_name};
use crate::{jobs, models, AppState};

/// The run in progress, if any: what Stop aborts.
#[derive(Default)]
pub struct WriteRuns(Mutex<Option<AbortHandle>>);

impl WriteRuns {
    /// Whether a scenario is being written now.
    pub fn is_busy(&self) -> bool {
        self.0
            .lock()
            .is_ok_and(|slot| slot.as_ref().is_some_and(|h| !h.is_finished()))
    }
}

#[cfg(feature = "personal-cli")]
const SIGN_IN_FIRST: &str = "Switch on \"Use my own plan\" in the chat and sign in first.";

/// The provider a route names, ready to call, or a plain-words reason it cannot be.
pub(crate) async fn provider_for(
    app: &tauri::AppHandle,
    id: &str,
    role: &str,
) -> Result<Arc<dyn LlmProvider>, String> {
    let adapter = |e: takeforge_providers::ProviderError| format!("Could not set up {id}: {e}");
    let key = |name: &'static str| async move {
        crate::keys::read_key(id).await?.ok_or_else(|| {
            format!("No key is saved for {name}. Add one under Settings → API keys.")
        })
    };
    let _ = app;
    Ok(match id {
        "anthropic" => Arc::new(
            anthropic::Anthropic::new(anthropic::Config::new(key("Anthropic").await?)).map_err(adapter)?,
        ),
        "openai" => Arc::new(
            openai::OpenAiCompat::new(openai::Config::openai(key("OpenAI").await?)).map_err(adapter)?,
        ),
        "gemini" => Arc::new(gemini::Gemini::new(gemini::Config::new(key("Google Gemini").await?)).map_err(adapter)?),
        "manual" => {
            return Err(format!(
                "The {role} is set to copy-and-paste. Choose a model that answers by itself in Settings → Models, or use the paste steps below."
            ))
        }
        other if other.starts_with("local:") => {
            let name = &other["local:".len()..];
            let server = local::detect()
                .await
                .into_iter()
                .find(|s| s.name == name)
                .ok_or_else(|| format!("{name} is not running. Start it, then try again."))?;
            Arc::new(openai::OpenAiCompat::new(openai::Config::local(server.name, server.port)).map_err(adapter)?)
        }
        other => cli_provider(app, other)?,
    })
}

#[cfg(feature = "personal-cli")]
pub(crate) fn cli_provider(
    app: &tauri::AppHandle,
    id: &str,
) -> Result<Arc<dyn LlmProvider>, String> {
    let tool = crate::cli_provider::tool_of(id)
        .ok_or_else(|| format!("The provider \"{id}\" is not known."))?;
    let chat = app.state::<crate::chat::ChatState>();
    if !chat.enabled() {
        return Err(SIGN_IN_FIRST.into());
    }
    let program = crate::chat::find_program(tool)
        .ok_or_else(|| format!("{} is not installed on this computer.", tool.program()))?;
    let cwd = chat.workspace().map_err(|e| e.to_string())?;
    Ok(Arc::new(crate::cli_provider::CliProvider::new(
        tool, program, cwd,
    )))
}

#[cfg(not(feature = "personal-cli"))]
pub(crate) fn cli_provider(
    _app: &tauri::AppHandle,
    id: &str,
) -> Result<Arc<dyn LlmProvider>, String> {
    Err(format!("The provider \"{id}\" is not part of this build."))
}

/// Every provider the project's roles need (the reviewer only when the policy can use it).
async fn providers_for(
    app: &tauri::AppHandle,
    project: &takeforge_core::Project,
) -> Result<ProviderSet, String> {
    let mut set = ProviderSet::default();
    let mut roles = vec![(Role::Drafter, "writer"), (Role::Verifier, "fact checker")];
    if project.review_policy != ReviewPolicy::Never {
        roles.push((Role::Reviewer, "reviewer"));
    }
    let mut done: Vec<String> = Vec::new();
    for (role, name) in roles {
        let Some(route) = project.route(role) else {
            continue;
        };
        if done.contains(&route.provider) {
            continue;
        }
        set.insert(provider_for(app, &route.provider, name).await?);
        done.push(route.provider.clone());
    }
    Ok(set)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub(crate) async fn open_store(app: &tauri::AppHandle) -> Result<Store, String> {
    let data = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&data)
        .map_err(|e| format!("Could not prepare the data folder: {e}"))?;
    Store::open(data.join("takeforge.db"), CacheCaps::default())
        .await
        .map_err(|e| format!("Could not open the run history: {e}"))
}

/// Whether the last write of `job` was stopped, failed or cut off after its draft was done, so
/// "Continue writing" has something to go on with. Never while a write is running.
#[tauri::command]
pub async fn write_unfinished(
    app: tauri::AppHandle,
    runs: State<'_, WriteRuns>,
    job: std::path::PathBuf,
) -> Result<bool, String> {
    if runs.is_busy() {
        return Ok(false);
    }
    let store = open_store(&app).await?;
    let run = store.run_to_resume(&job_name(&job), "draft").await;
    Ok(run.map_err(|e| e.to_string())?.is_some())
}

/// The user put another scenario in place, so the unfinished run of `job` is not offered any more.
/// Best effort: the scenario is saved either way.
pub(crate) async fn forget_unfinished(app: &tauri::AppHandle, job: &Path) {
    let Ok(store) = open_store(app).await else {
        return;
    };
    if let Ok(Some(run)) = store.run_to_resume(&job_name(job), "draft").await {
        let _ = store.run_finish(&run, "replaced").await;
    }
}

/// Write the scenario for `job` with the chosen models; `resume` goes on with the unfinished run
/// (`write_unfinished`), whose finished steps are not asked or paid for again. Returns what `save_scenario` returns,
/// plus `tokens` (what the run used) and `edits` (the reviewer's, which the user may drop with
/// `drop_review_edit`). The cast is never approved here: the Cast screen is next.
#[tauri::command]
pub async fn write_scenario(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    runs: State<'_, WriteRuns>,
    job: std::path::PathBuf,
    resume: bool,
) -> Result<Value, String> {
    let root = state
        .settings
        .lock()
        .await
        .shorts_root
        .clone()
        .ok_or("Choose the video engine folder in Settings first.")?;
    let job = jobs::job_dir(&root, &job)?;
    let topic = jobs::topic_of(&job).ok_or("This video has no topic yet.")?;
    let project = models::load_project(&models::project_path(&app)?)?;
    // In English before the pack takes it from the file.
    crate::channels::brief_for(&app, &job).await?;
    let pack = Arc::new(
        tauri::async_runtime::spawn_blocking({
            let job = job.clone();
            move || crate::looks::pack_for(&job)
        })
        .await
        .map_err(|e| e.to_string())??,
    );
    let providers = providers_for(&app, &project).await?;
    let english = crate::english::topic(&app, &job, &topic).await?;
    let store = open_store(&app).await?;
    let topics = jobs::topics_to_avoid(&root, &job, &topic);
    let name = job_name(&job);
    let unfinished = store
        .run_to_resume(&name, "draft")
        .await
        .map_err(|e| e.to_string())?;
    // Not going on with what a stopped run left: the user wants another text.
    let fresh = !resume
        && store
            .left_replies(&name, "draft")
            .await
            .map_err(|e| e.to_string())?;
    let run_id = unfinished
        .filter(|_| resume)
        .unwrap_or_else(|| format!("{name}-{}", unix_now()));

    let events = app.clone();
    let event_job = job.clone();
    let engine = TextEngine::new(
        pack.clone(),
        store.clone(),
        providers,
        project,
        CacheCaps::default(),
    )
    .with_progress(Arc::new(move |step| {
        let _ = events.emit("write-progress", json!({ "job": event_job, "step": step }));
        usage::changed(&events);
    }));
    let request = RunRequest {
        run_id: run_id.clone(),
        job: name,
        topic: english,
        topics,
        fresh,
    };

    // The lock is held only inside this block: a guard must not live across an await.
    let task = {
        let mut slot = runs
            .0
            .lock()
            .map_err(|_| "The write state is unavailable.")?;
        if slot.as_ref().is_some_and(|h| !h.is_finished()) {
            return Err("A scenario is already being written. Wait for it or press Stop.".into());
        }
        let task = tauri::async_runtime::spawn(async move { engine.run(&request).await });
        *slot = Some(task.inner().abort_handle());
        task
    };
    let outcome = task.await;
    if let Ok(mut slot) = runs.0.lock() {
        *slot = None;
    }
    usage::changed(&app);
    let written = match outcome {
        Ok(result) => result.map_err(|e| e.to_string())?,
        Err(_) => return Err("Stopped. The saved scenario was not changed.".into()),
    };
    let text = written.scenario.to_string();
    let pack_for_save = pack.clone();
    let edits = written.edits.clone();
    let saved = tauri::async_runtime::spawn_blocking(move || {
        let saved = jobs::save_scenario(&pack_for_save, &root, Path::new(&job), &text)?;
        // Best effort: the scenario is saved; losing the list only hides the Drop buttons later.
        let _ = jobs::save_review_edits(&root, Path::new(&job), &edits);
        Ok::<_, String>(saved)
    })
    .await
    .map_err(|e| e.to_string())??;
    let totals = store.ledger_totals(&run_id).await.ok();
    let mut out = saved;
    out["tokens"] = json!(totals.map_or(0, |t| t.input_tokens
        + t.cached_input_tokens
        + t.output_tokens));
    out["edits"] = json!(written.edits);
    Ok(out)
}

/// Stop the write in progress; no scenario is saved, but its finished steps are kept.
#[tauri::command]
pub fn write_stop(runs: State<'_, WriteRuns>) {
    if let Ok(mut slot) = runs.0.lock() {
        if let Some(handle) = slot.take() {
            handle.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WriteRuns;

    #[tokio::test]
    async fn a_run_counts_as_busy_until_it_ends() {
        let runs = WriteRuns::default();
        assert!(!runs.is_busy());
        let task = tokio::spawn(std::future::pending::<()>());
        *runs.0.lock().expect("lock") = Some(task.abort_handle());
        assert!(runs.is_busy());
        task.abort();
        let _ = task.await;
        assert!(!runs.is_busy());
    }
}
