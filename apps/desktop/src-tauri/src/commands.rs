//! IPC commands exposed to the UI. Each one has a typed twin in `src/lib/ipc.ts`.
//! Errors are returned as plain-language strings the UI shows as-is.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};
use takeforge_core::{HeavyJobKind, HeavyJobLock};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::jobs::{self, JobSummary};
use crate::settings::{python_in, PipelineSettings};
use crate::AppState;

/// Basic app status for the UI header.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    name: &'static str,
    version: &'static str,
    heavy_job_running: bool,
    /// Whether this build has the own-plan CLI route (ADR-0008).
    personal_cli: bool,
}

/// Return the app name, version and whether a heavy job is running.
#[tauri::command]
pub fn app_info(lock: State<'_, HeavyJobLock>) -> AppInfo {
    AppInfo {
        name: "Takeforge",
        version: env!("CARGO_PKG_VERSION"),
        heavy_job_running: lock.is_busy(),
        personal_cli: cfg!(feature = "personal-cli"),
    }
}

/// Current pipeline settings (auto-detected on first run).
#[tauri::command]
pub async fn get_pipeline_settings(state: State<'_, AppState>) -> Result<PipelineSettings, String> {
    Ok(state.settings.lock().await.clone())
}

/// Save pipeline settings and point the worker at them.
#[tauri::command]
pub async fn save_pipeline_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: PipelineSettings,
) -> Result<(), String> {
    // One critical section for file + worker + stored copy, so two saves cannot interleave and
    // leave the worker pointed at other paths than the stored settings. A dedicated lock (not the
    // settings mutex) keeps readers such as `list_jobs` responsive while `configure` waits for a
    // running worker call to finish.
    let _saving = state.settings_save.lock().await;
    settings
        .save(&state.settings_path)
        .map_err(|e| format!("Could not save settings: {e}"))?;
    state
        .worker
        .configure(settings.worker_spec(&state.worker_package_dir))
        .await;
    allow_output(&app, &settings);
    *state.settings.lock().await = settings;
    Ok(())
}

/// Suggest the virtual-environment Python inside a chosen pipeline folder.
#[tauri::command]
pub fn suggest_python(shorts_root: PathBuf) -> Option<PathBuf> {
    python_in(Path::new(&shorts_root))
}

/// Run the pipeline health checklist in the worker.
#[tauri::command]
pub async fn pipeline_health(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    call_worker(&app, &state, "shorts.health", json!({})).await
}

/// Duplicate check for a typed topic (closest produced videos, and whether it is blocked).
/// Native since TF-00066: reads the pipeline's topic log, no worker.
#[tauri::command]
pub async fn check_topic(
    state: State<'_, AppState>,
    channel: Option<String>,
    topic: String,
) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    tauri::async_runtime::spawn_blocking(move || {
        jobs::check_topic(&root, channel.as_deref(), &topic)
    })
    .await
    .map_err(|e| format!("The check failed: {e}"))?
}

/// Create a job folder with a scenario template; a blocked duplicate is refused.
#[tauri::command]
pub async fn create_job(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    channel: Option<String>,
    topic: String,
    look: Option<String>,
    language: Option<String>,
) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M").to_string();
    let job = tauri::async_runtime::spawn_blocking(move || {
        let channels = crate::channels::load(&root)?;
        let channel = crate::channels::pick(&channels, channel.as_deref())
            .ok_or("Describe your channel first.")?;
        let job = jobs::create_job(&root, Some(&channel.id), &topic, false, &stamp)?;
        let pack = crate::looks::load_pack()?;
        if let Some(look) = look {
            crate::looks::save_look(&pack, &job, &look)?;
        }
        let language = language.as_ref().unwrap_or(&channel.language);
        crate::looks::save_language(&pack, &job, language)?;
        Ok::<_, String>(job)
    })
    .await
    .map_err(|e| format!("Creating the video failed: {e}"))??;
    crate::usage::claim(&app, crate::usage::IDEAS_RUN, &job).await;
    Ok(json!({ "job": job }))
}

/// The configured pipeline folder, or a plain-words error when none is set.
pub(crate) async fn pipeline_root(state: &AppState) -> Result<PathBuf, String> {
    state
        .settings
        .lock()
        .await
        .shorts_root
        .clone()
        .ok_or_else(|| "Choose the video engine folder in Settings first.".to_string())
}

/// The hand-off prompt the user pastes into their own chat model. Built natively from the pack
/// (TF-00066); only the job's topic is read from its `scenario.json`.
#[tauri::command]
pub async fn scenario_prompt(app: AppHandle, job: PathBuf) -> Result<Value, String> {
    let topic = job_topic(job.clone())?;
    // The same for what the channel is about: its own words when nothing can translate.
    let _ = crate::channels::brief_for(&app, &job).await;
    // Someone who only copies and pastes may have no model here that can translate.
    let english = crate::english::topic(&app, &job, &topic).await;
    let english = english.unwrap_or_else(|_| topic.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let pack = crate::looks::pack_for(&job)?;
        Ok(json!({ "job": job, "topic": topic, "prompt": pack.handoff_prompt(&english) }))
    })
    .await
    .map_err(|e| format!("The prompt task failed: {e}"))?
}

/// The topic of a video, as the user wrote it.
#[tauri::command]
pub fn job_topic(job: PathBuf) -> Result<String, String> {
    let file = job.join("scenario.json");
    let text = std::fs::read_to_string(&file)
        .map_err(|e| format!("Could not read {}: {e}", file.display()))?;
    let current: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not valid JSON: {e}", file.display()))?;
    let topic = current
        .get("topic")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if topic.is_empty() {
        return Err(format!(
            "Job folder {} has no topic in scenario.json.",
            job.display()
        ));
    }
    Ok(topic)
}

/// Validate the pasted chat reply and save it as the job's `scenario.json`. Native since
/// TF-00066: no worker call.
#[tauri::command]
pub async fn save_scenario(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
    scenario: String,
) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    let saved = run_with_pack(job.clone(), move |pack, job| {
        jobs::save_scenario(pack, &root, job, &scenario)
    })
    .await?;
    crate::write::forget_unfinished(&app, &job).await;
    Ok(saved)
}

/// Bring back a video whose `scenario.json` is damaged (`jobs::repair_scenario`). `true` when the
/// previous copy was used, `false` when it starts again from its topic.
#[tauri::command]
pub async fn repair_scenario(state: State<'_, AppState>, job: PathBuf) -> Result<bool, String> {
    let root = pipeline_root(&state).await?;
    tauri::async_runtime::spawn_blocking(move || jobs::repair_scenario(&root, &job))
        .await
        .map_err(|e| format!("The repair failed: {e}"))?
}

/// The scenario already saved for a job (`scenario` is null while there is only the template).
#[tauri::command]
pub async fn saved_scenario(state: State<'_, AppState>, job: PathBuf) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    run_with_pack(job, move |pack, job| jobs::saved_scenario(pack, &root, job)).await
}

/// Put back the writer's text where the reviewer changed it (`jobs::drop_review_edit`).
#[tauri::command]
pub async fn drop_review_edit(
    state: State<'_, AppState>,
    job: PathBuf,
    path: String,
    before: String,
    after: String,
) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    run_with_pack(job, move |pack, job| {
        jobs::drop_review_edit(pack, &root, job, &path, &before, &after)
    })
    .await
}

/// Load the pack in the language of `job` and run `work` on a blocking thread (disk reads and
/// writes, regex work).
async fn run_with_pack<T: Send + 'static>(
    job: PathBuf,
    work: impl FnOnce(&takeforge_packs::Pack, &Path) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let pack = crate::looks::pack_for(&job)?;
        work(&pack, &job)
    })
    .await
    .map_err(|e| format!("The task failed: {e}"))?
}

/// Quality report for a job: cast status, AI-slop findings and Veo realism risks.
#[tauri::command]
pub async fn check_job(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    run_with_pack(job, move |pack, job| {
        let hands = crate::models::channel_hands(&app, pack)?;
        jobs::check_job(pack, &root, job, &hands)
    })
    .await
}

/// Every visible entity the user must approve, for the cast form.
#[tauri::command]
pub async fn cast_entities(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    run_with_pack(job, move |pack, job| {
        let hands = crate::models::channel_hands(&app, pack)?;
        jobs::cast_entities(pack, &root, job, &hands)
    })
    .await
}

/// The names and looks of the cast in the app's language, by their English (to show only).
#[tauri::command]
pub async fn cast_words(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
    texts: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    let job = jobs::job_dir(&pipeline_root(&state).await?, &job)?;
    crate::english::cast_words(&app, &job, texts).await
}

/// Write the approved looks, which are in English by now, into the scenario and approve the cast.
#[tauri::command]
pub async fn save_cast(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
    answers: HashMap<String, String>,
) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    let answers = json!(answers);
    run_with_pack(job, move |pack, job| {
        let hands = crate::models::channel_hands(&app, pack)?;
        let set = crate::models::channel_set(&app)?;
        jobs::save_cast(pack, &root, job, &hands, &set, &answers)
    })
    .await
}

/// [`save_cast`] for the conversation, whose model may hand on the user's own words. The clip
/// prompts are English and the looks go into them; what stands there already is kept.
pub async fn save_told_cast(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
    mut answers: HashMap<String, String>,
) -> Result<Value, String> {
    let root = pipeline_root(&state).await?;
    let has = jobs::read_scenario_file(&jobs::job_dir(&root, &job)?).unwrap_or_default();
    for (entity, look) in &mut answers {
        if has["visual_bible"][entity.as_str()].as_str() != Some(look.as_str()) {
            let count = crate::english::For::job(&job);
            // Without a model that translates, the user's own words are better than none.
            if let Ok(english) = crate::english::to_english(&app, look, &count).await {
                *look = english;
            }
        }
    }
    // Only now: translating takes a while, and must not hold up the user's own work.
    let _alone = alone(&app)?;
    save_cast(app.clone(), state, job, answers).await
}

/// For the conversation's quick changes of a script: refused while a step reads or writes one, and
/// no step starts while the guard is held. The commands of the long steps do this themselves.
pub(crate) fn alone(app: &AppHandle) -> Result<takeforge_core::HeavyJobGuard, String> {
    if app.state::<crate::write::WriteRuns>().is_busy() {
        return Err(BUSY.into());
    }
    app.state::<HeavyJobLock>()
        .try_acquire(HeavyJobKind::MediaAssembly)
        .ok_or_else(|| BUSY.to_owned())
}

/// Refusal while another long job holds the heavy-job permit.
pub(crate) const BUSY: &str = "Another long job is running. Wait for it to finish, then try again.";

/// Make the narration and the clip brief (Kokoro on this machine, about a minute). Holds the
/// heavy-job permit, so it refuses while another long job runs. Progress arrives as
/// `worker-progress` events (`narration`, then `brief`); `cancel_job` stops it.
#[tauri::command]
pub async fn prepare_job(
    app: AppHandle,
    state: State<'_, AppState>,
    lock: State<'_, HeavyJobLock>,
    job: PathBuf,
) -> Result<Value, String> {
    let _permit = lock
        .try_acquire(HeavyJobKind::TextToSpeech)
        .ok_or_else(|| BUSY.to_owned())?;
    state.worker.begin_long_job();
    let voice = chosen_voice(&app);
    call_worker(
        &app,
        &state,
        "shorts.prepare",
        json!({ "job": job, "voice": voice }),
    )
    .await
}

/// Scenes, lengths and waveform of a job's narration (light; `ready` is false before
/// `prepare_job` has run).
#[tauri::command]
pub async fn narration(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
) -> Result<Value, String> {
    let voice = chosen_voice(&app);
    call_worker(
        &app,
        &state,
        "shorts.narration",
        json!({ "job": job, "voice": voice }),
    )
    .await
}

/// One line in `voice`, so it can be heard before it is chosen (`shorts.voice_sample`, TF-00165);
/// returns the sound file. Loads Kokoro like the narration, so it holds the heavy-job permit.
#[tauri::command]
pub async fn voice_sample(
    app: AppHandle,
    state: State<'_, AppState>,
    lock: State<'_, HeavyJobLock>,
    voice: String,
) -> Result<Value, String> {
    let _permit = lock
        .try_acquire(HeavyJobKind::TextToSpeech)
        .ok_or_else(|| BUSY.to_owned())?;
    state.worker.begin_long_job();
    call_worker(
        &app,
        &state,
        "shorts.voice_sample",
        json!({ "voice": voice }),
    )
    .await
}

/// The narration voice from Settings → Models; "" (the legacy default) when none is saved or
/// `project.toml` cannot be read, so a broken settings file never blocks the narration.
pub(crate) fn chosen_voice(app: &AppHandle) -> String {
    crate::models::project_path(app)
        .and_then(|p| crate::models::load_project(&p))
        .map(|p| p.voice)
        .unwrap_or_default()
}

/// Clip cards for the Clips stage (`shorts.clips`): per-scene full Veo prompt, target length,
/// expected filename and imported clip path if present (`ready` is false before `prepare_job`).
#[tauri::command]
pub async fn clips(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
) -> Result<Value, String> {
    call_worker(&app, &state, "shorts.clips", json!({ "job": job })).await
}

/// Split a downloaded clip at its hard cuts and make one preview frame per shot
/// (`shorts.clip_segments`). FFmpeg runs a few seconds, so it holds the heavy-job permit and can
/// be cancelled like any long job.
#[tauri::command]
pub async fn clip_segments(
    app: AppHandle,
    state: State<'_, AppState>,
    lock: State<'_, HeavyJobLock>,
    job: PathBuf,
    src: PathBuf,
) -> Result<Value, String> {
    let _permit = lock
        .try_acquire(HeavyJobKind::MediaAssembly)
        .ok_or_else(|| BUSY.to_owned())?;
    state.worker.begin_long_job();
    call_worker(
        &app,
        &state,
        "shorts.clip_segments",
        json!({ "job": job, "src": src }),
    )
    .await
}

/// Import a downloaded clip as scene `scene`'s video, keeping shot `segment` of a merged file
/// (`shorts.add_clip`; default the last shot). The previous clip moves to `old_clips/`; a failed
/// import leaves the scene exactly as it was. Returns the updated Clips stage.
#[tauri::command]
pub async fn add_clip(
    app: AppHandle,
    state: State<'_, AppState>,
    lock: State<'_, HeavyJobLock>,
    job: PathBuf,
    src: PathBuf,
    scene: u32,
    segment: Option<u32>,
) -> Result<Value, String> {
    if scene == 0 || segment == Some(0) {
        return Err("Scenes and shots are numbered from 1.".to_owned());
    }
    let _permit = lock
        .try_acquire(HeavyJobKind::MediaAssembly)
        .ok_or_else(|| BUSY.to_owned())?;
    state.worker.begin_long_job();
    let imported = call_worker(
        &app,
        &state,
        "shorts.add_clip",
        json!({ "job": job, "src": src, "scene": scene, "segment": segment }),
    )
    .await?;
    // Of a file with several shots the user may still want another one; it goes with the old ones.
    if segment.is_none() {
        crate::gemini::forget_download(&app, &src);
    }
    Ok(imported)
}

/// The Video stage (`shorts.video`): missing clips, and the built video if there is one (light).
#[tauri::command]
pub async fn video(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
) -> Result<Value, String> {
    call_worker(&app, &state, "shorts.video", json!({ "job": job })).await
}

/// Build `video.mp4` from the clips and the narration (`shorts.assemble`: fit, join, word-timed
/// subtitles, mix, thumbnails, upload text; a few minutes). Holds the heavy-job permit;
/// progress arrives as `worker-progress` events and `cancel_job` stops it with its FFmpeg.
#[tauri::command]
pub async fn assemble_job(
    app: AppHandle,
    state: State<'_, AppState>,
    lock: State<'_, HeavyJobLock>,
    job: PathBuf,
) -> Result<Value, String> {
    let _permit = lock
        .try_acquire(HeavyJobKind::MediaAssembly)
        .ok_or_else(|| BUSY.to_owned())?;
    state.worker.begin_long_job();
    call_worker(
        &app,
        &state,
        "shorts.assemble",
        json!({ "job": job, "record_topic": true }),
    )
    .await
}

/// The upload text of a built video (`shorts.upload`: title, description, hashtags,
/// thumbnails, published state; light).
#[tauri::command]
pub async fn upload_text(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
) -> Result<Value, String> {
    call_worker(&app, &state, "shorts.upload", json!({ "job": job })).await
}

/// Keep the user's own title, description and hashtags (`shorts.save_upload_text`; the worker
/// checks YouTube's limits). Saving the build's own text takes the user's version away.
#[tauri::command]
pub async fn save_upload_text(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
    text: Value,
) -> Result<Value, String> {
    let params = json!({ "job": job, "text": text });
    call_worker(&app, &state, "shorts.save_upload_text", params).await
}

/// Mark the video published on YouTube (with its link, optional) or take the mark back
/// (`shorts.save_published`; the worker checks the link is a YouTube one).
#[tauri::command]
pub async fn save_published(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
    published: bool,
    url: Option<String>,
) -> Result<Value, String> {
    call_worker(
        &app,
        &state,
        "shorts.save_published",
        json!({ "job": job, "published": published, "url": url }),
    )
    .await
}

/// How every video looks and sounds: speed, subtitles, music (`shorts.style`, TF-00162).
#[tauri::command]
pub async fn video_style(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    call_worker(&app, &state, "shorts.style", json!({})).await
}

/// Save the given style values (`shorts.save_style`; the worker checks them and copies a chosen
/// music file into the engine folder).
#[tauri::command]
pub async fn save_video_style(
    app: AppHandle,
    state: State<'_, AppState>,
    change: Value,
) -> Result<Value, String> {
    call_worker(&app, &state, "shorts.save_style", change).await
}

/// Fixed YouTube Studio upload page opened by the Video stage ("Open YouTube Studio").
const YOUTUBE_STUDIO_URL: &str = "https://studio.youtube.com/";

/// Draw the video's scenario as carousel slides in the job folder (`shorts.carousel`, TF-00114:
/// FFmpeg, a few seconds, no model call); returns the upload view with the slides.
#[tauri::command]
pub async fn carousel_make(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
) -> Result<Value, String> {
    call_worker(&app, &state, "shorts.carousel", json!({ "job": job })).await
}

/// Open YouTube Studio in the user's default browser, where they upload the video themselves
/// (the app never signs in to or automates YouTube).
#[tauri::command]
pub fn open_youtube_studio() -> Result<(), String> {
    open_url(YOUTUBE_STUDIO_URL)
        .map_err(|e| format!("Could not open YouTube Studio in your browser: {e}"))
}

pub(crate) fn open_url(url: &str) -> std::io::Result<()> {
    use std::process::Command;
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(url);
        c
    } else if cfg!(target_os = "windows") {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", url]);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    let mut child = cmd.spawn()?;
    // `open`/`xdg-open` exit at once; reap them so no finished process lingers until the app
    // quits (tester note 37). The thread lives only as long as the opener.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Stop the long job that is running (narration now; clips and assembly later). The worker is
/// stopped and restarts on the next request; the job's files stay as the step left them.
#[tauri::command]
pub fn cancel_job(state: State<'_, AppState>) {
    state.worker.cancel();
}

/// The jobs list plus, when it cannot be built, a plain-language hint for the empty state.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobsList {
    jobs: Vec<JobSummary>,
    /// Set when no pipeline folder is configured, or the folder cannot be read; the UI links to
    /// Settings → Video engine (or to the privacy settings when `denied`).
    hint: Option<String>,
    /// The system refused to let the app read the videos folder (macOS: Documents access denied).
    denied: bool,
}

/// What the library says when the system refuses to let the app read the videos folder.
const DENIED: &str = if cfg!(target_os = "macos") {
    "macOS has not allowed Takeforge to open your videos folder. Turn Takeforge on under Privacy & \
     Security → Files and Folders, then press Refresh."
} else {
    "Takeforge is not allowed to open your videos folder. Check the folder's permissions, then \
     press Refresh."
};

/// List video jobs in the configured pipeline's `output/` folder, newest first.
///
/// Reads folders in Rust on a blocking thread; never starts the Python worker.
#[tauri::command]
pub async fn list_jobs(state: State<'_, AppState>) -> Result<JobsList, String> {
    let Some(root) = state.settings.lock().await.shorts_root.clone() else {
        return Ok(JobsList {
            jobs: Vec::new(),
            hint: Some(
                "Choose your pipeline folder in Settings → Video engine to see your videos.".into(),
            ),
            denied: false,
        });
    };
    // On macOS the first read of a Documents folder waits for the user's answer to the system's
    // access question; a refusal must not look like an empty library.
    let jobs = tauri::async_runtime::spawn_blocking(move || jobs::list_jobs(&root))
        .await
        .map_err(|e| format!("Could not read the videos folder: {e}"))?;
    Ok(match jobs {
        Some(jobs) => JobsList {
            jobs,
            hint: None,
            denied: false,
        },
        None => JobsList {
            jobs: Vec::new(),
            hint: Some(DENIED.into()),
            denied: true,
        },
    })
}

/// Open the system's privacy settings at Files and Folders, where the user lets Takeforge read
/// the videos folder (macOS only).
#[tauri::command]
pub fn open_privacy_settings() -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("This button is only for macOS.".into());
    }
    open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders")
        .map_err(|e| format!("Could not open System Settings: {e}"))
}

/// Show a job in the OS file manager (Finder / Explorer), selecting its video when done.
///
/// Only folders inside the configured `output/` are accepted (`jobs::reveal_target`).
#[tauri::command]
pub async fn reveal_job(state: State<'_, AppState>, job: PathBuf) -> Result<(), String> {
    let root = state.settings.lock().await.shorts_root.clone();
    let target = root
        .and_then(|r| jobs::reveal_target(&r, &job))
        .ok_or("That video is not in your videos folder.")?;
    reveal(&target).map_err(|e| format!("Could not open the file manager: {e}"))
}

/// Copy a finished video to the place the user chose in the save dialog (`jobs::copy_video`).
#[tauri::command]
pub async fn save_video_copy(
    state: State<'_, AppState>,
    job: PathBuf,
    target: PathBuf,
) -> Result<(), String> {
    let root = state.settings.lock().await.shorts_root.clone();
    let root = root.ok_or("That video is not in your videos folder.")?;
    tokio::task::spawn_blocking(move || jobs::copy_video(&root, &job, &target))
        .await
        .map_err(|e| e.to_string())?
}

/// What the delete dialog shows about a video: its size, and whether its topic is in the pipeline's
/// topic log (which blocks making the same topic again).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteInfo {
    bytes: u64,
    topic: Option<String>,
    topic_logged: bool,
}

/// Size and topic-log status of a video, for the delete dialog.
#[tauri::command]
pub async fn job_delete_info(
    state: State<'_, AppState>,
    job: PathBuf,
) -> Result<DeleteInfo, String> {
    let root = state.settings.lock().await.shorts_root.clone();
    let (root, target) = root
        .and_then(|r| jobs::delete_target(&r, &job).map(|t| (r, t)))
        .ok_or("That video is not in your videos folder.")?;
    // Walking a folder is disk work: keep it off the async runtime (PERFORMANCE.md rule 1).
    tokio::task::spawn_blocking(move || {
        let topic = jobs::topic_of(&target);
        let channel = crate::channels::written_id(&target);
        DeleteInfo {
            bytes: jobs::dir_size(&target),
            topic_logged: topic
                .as_deref()
                .is_some_and(|t| jobs::topic_logged(&root, channel.as_deref(), t)),
            topic,
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Move a video's folder to the Trash (Recycle Bin on Windows), and, when asked, take its topic
/// out of the topic log so the same topic can be made again. Its saved conversations go with it.
/// `Ok(Some(note))` means the video is gone but some bookkeeping failed; the UI shows the note.
///
/// Refused while a long job runs (it may be writing in that folder) and for anything but a job
/// folder inside the configured `output/` (`jobs::delete_target`).
#[tauri::command]
pub async fn delete_job(
    app: AppHandle,
    state: State<'_, AppState>,
    lock: State<'_, HeavyJobLock>,
    job: PathBuf,
    forget_topic: bool,
) -> Result<Option<String>, String> {
    #[cfg(feature = "personal-cli")]
    use tauri::Manager;
    // Held until the folder is gone, so no long job can start writing into it meanwhile.
    let _permit = lock
        .try_acquire(HeavyJobKind::MediaAssembly)
        .ok_or("A long job is running. Wait for it to finish, then try again.")?;
    let root = state.settings.lock().await.shorts_root.clone();
    let (root, target) = root
        .and_then(|r| jobs::delete_target(&r, &job).map(|t| (r, t)))
        .ok_or("That video is not in your videos folder.")?;
    let topic = jobs::topic_of(&target);
    let channel = crate::channels::written_id(&target);
    let folder = target.clone();
    tokio::task::spawn_blocking(move || move_to_trash(&folder))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Could not move the video to the Trash: {e}"))?;
    // The folder is gone; what is left is bookkeeping, and a failure there must not hide that.
    let mut notes = Vec::new();
    if let (true, Some(topic)) = (forget_topic, topic) {
        if let Err(e) = jobs::forget_topic(&root, channel.as_deref(), &topic) {
            notes.push(format!("its topic is still in the topic log ({e})"));
        }
    }
    #[cfg(feature = "personal-cli")]
    if let Some(chat) = app.try_state::<crate::chat::ChatState>() {
        chat.forget_job(&[job.as_path(), target.as_path()]);
    }
    let _ = &app;
    Ok((!notes.is_empty()).then(|| {
        format!(
            "The video was moved to the Trash, but {}.",
            notes.join("; ")
        )
    }))
}

/// Put a folder in the OS Trash. On macOS the file manager call is used, which needs no
/// permission prompt (the Finder route would ask to control Finder).
pub(crate) fn move_to_trash(path: &Path) -> Result<(), trash::Error> {
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut context = trash::TrashContext::default();
        context.set_delete_method(DeleteMethod::NsFileManager);
        context.delete(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        trash::delete(path)
    }
}

/// Ask the OS file manager to show `path`. Spawns and does not wait (no process kept).
pub(crate) fn reveal(path: &Path) -> std::io::Result<()> {
    use std::process::Command;
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg("-R").arg(path);
        c
    } else if cfg!(target_os = "windows") {
        let mut c = Command::new("explorer");
        c.arg(format!("/select,{}", without_verbatim(path).display()));
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(path.parent().unwrap_or(path));
        c
    };
    let mut child = cmd.spawn()?;
    // `open`/`xdg-open` exit at once; reap them so no finished process lingers until the app
    // quits (tester note 37). The thread lives only as long as the opener.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// `path` without the `\\?\` prefix that `canonicalize` adds on Windows: `explorer /select,`
/// does not understand it and opens a default folder instead.
fn without_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// Let the webview load pictures and videos from the pipeline's `output/` and `pictures/`.
///
/// The asset protocol starts with an empty scope (tauri.conf.json); only these folders are added,
/// read-only, when settings are loaded or saved. Hidden folders inside it (the clip import's
/// `.import/` previews) are included: on macOS and Linux the scope hides dot-folders unless
/// `requireLiteralLeadingDot` is off in tauri.conf.json.
pub fn allow_output(app: &AppHandle, settings: &PipelineSettings) {
    use tauri::Manager;
    if let Some(root) = &settings.shorts_root {
        for folder in ["output", crate::pictures::FOLDER] {
            let _ = app
                .asset_protocol_scope()
                .allow_directory(root.join(folder), true);
        }
    }
}

/// Call a worker method, forwarding its notifications to the UI as `worker-progress` events.
pub(crate) async fn call_worker(
    app: &AppHandle,
    state: &AppState,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    let notify = |name: &str, params: &Value| {
        if name == "progress" {
            let _ = app.emit("worker-progress", params.clone());
        }
    };
    state
        .worker
        .call(method, params, &notify)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_verbatim_prefix_is_dropped_for_the_file_manager() {
        for (given, plain) in [
            (r"\\?\C:\Users\me\output\job", r"C:\Users\me\output\job"),
            (r"\\?\UNC\host\share\job", r"\\host\share\job"),
            (r"C:\Users\me\job", r"C:\Users\me\job"),
            ("/Users/me/job", "/Users/me/job"),
        ] {
            assert_eq!(without_verbatim(Path::new(given)), PathBuf::from(plain));
        }
    }

    /// Touches the real OS Trash, so it is run by hand (`cargo test -- --ignored`), not in CI.
    #[test]
    #[ignore = "puts a folder in the real Trash"]
    fn a_folder_goes_to_the_trash() {
        let dir = std::env::temp_dir().join(format!("takeforge-trash-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).expect("mkdir");
        std::fs::write(dir.join("sub").join("a.txt"), "x").expect("write");
        move_to_trash(&dir).expect("trash");
        assert!(!dir.exists());
    }
}
