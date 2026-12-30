//! Video jobs list (home screen).
//!
//! A job is a folder in `<pipeline>/output/` that holds a `scenario.json`. Its current step is
//! inferred only from files the legacy pipeline writes, so the list is always truthful and a job
//! can be resumed at any screen. Reading happens here in Rust: listing folders must never start
//! the Python worker (PERFORMANCE.md rule 1). The list is capped at [`MAX_JOBS`] (rule 4).
//!
//! The inference mirrors the legacy pipeline (`~/Documents/shorts/shorts/pipeline.py`):
//! - `prepare` refuses to run until the cast is approved, then writes `timing.json`, `BRIEF.md`
//!   and the clip folder;
//! - the outro is always appended to the scenes (`_full_scenes`), so a video needs
//!   `scenes + 1` clips named `01.mp4`, `02.mp4`, … (`brief.clip_name`);
//! - `assemble` writes `video.mp4`.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

/// Upper bound on jobs returned, newest first (keeps the UI list and memory bounded).
pub const MAX_JOBS: usize = 500;

/// Clip folder used when the pipeline's `settings.json` does not name one.
const DEFAULT_CLIP_DIR: &str = "veo_clips";

/// Placeholder title the scenario template ships with; the topic is shown instead.
const PLACEHOLDER_TITLE: &str = "How to ...";

/// Where a job is in the flow; maps to the screens in docs/UX_SHORTS_FLOW.md.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// `scenario.json` cannot be read; [`repair_scenario`] brings the video back.
    Damaged,
    /// Scenario still being written.
    Scenario,
    /// Scenario written; quality report and cast approval pending.
    Quality,
    /// Cast approved; narration and brief not produced yet.
    Narration,
    /// Brief ready; waiting for video clips.
    Clips,
    /// Every clip imported; ready to assemble.
    Assemble,
    /// Final video exists.
    Done,
}

/// One row of the jobs list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSummary {
    /// Folder name (starts with `YYYYMMDD-HHMM_`); unique within the output folder.
    pub id: String,
    /// Job folder.
    pub path: PathBuf,
    /// Video title from the scenario, or the topic while the title is still the placeholder.
    pub title: String,
    /// Current step.
    pub step: Step,
    /// Expected clips already present.
    pub clips_done: usize,
    /// Clips needed (scenes + outro).
    pub clips_total: usize,
    /// Cover picture the pipeline wrote (`thumbnail_1.png`, …), if any.
    pub thumbnail: Option<PathBuf>,
    /// Final video, once the job is done.
    pub video: Option<PathBuf>,
    /// The user marked the finished video as published on YouTube (`published.json`).
    pub published: bool,
    /// Id of its channel; `None` = the first one (`channels.rs`).
    pub channel: Option<String>,
    /// Id of its library in the channel; `None` = the first one.
    pub library: Option<String>,
}

/// Cover pictures the legacy pipeline may write, in order of preference.
const THUMBNAILS: [&str; 4] = [
    "thumbnail_1.png",
    "thumbnail.png",
    "thumbnail_1.jpg",
    "thumbnail.jpg",
];

fn thumbnail_of(dir: &Path) -> Option<PathBuf> {
    THUMBNAILS
        .iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file())
}

/// List the jobs of the pipeline at `shorts_root`, newest first.
///
/// A missing or unreadable output folder is an empty list, not an error: a fresh pipeline simply
/// has no videos yet. `None` only when the system refuses access (macOS asks before an app may
/// read the Documents folder), so a refusal never looks like an empty library. A video whose
/// `scenario.json` is damaged is listed as [`Step::Damaged`], never left out.
pub fn list_jobs(shorts_root: &Path) -> Option<Vec<JobSummary>> {
    let output_dir = shorts_root.join("output");
    let clip_dir = clip_dir_name(shorts_root);
    let entries = match std::fs::read_dir(&output_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return None,
        Err(_) => return Some(Vec::new()),
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| is_video_folder(p))
        .collect();
    // Folder names start with a sortable timestamp, so name order is creation order.
    dirs.sort_unstable_by(|a, b| b.file_name().cmp(&a.file_name()));
    // `take` stops reading folders once the cap is reached.
    Some(
        dirs.iter()
            .filter_map(|d| summarize(d, &clip_dir))
            .take(MAX_JOBS)
            .collect(),
    )
}

/// Whether `dir` holds a video: its scenario, or at least the copy kept of an earlier one.
pub(crate) fn is_video_folder(dir: &Path) -> bool {
    dir.join("scenario.json").is_file() || dir.join(PREVIOUS).is_file()
}

/// Whether `v` has the shape every screen needs: a list of scenes, and a topic or a title.
fn is_scenario(v: &Value) -> bool {
    let scenes = v["scenes"].as_array();
    scenes.is_some_and(|l| l.iter().all(Value::is_object))
        && ["topic", "title"].iter().any(|k| !text_of(v, k).is_empty())
}

/// The scenario in `file`; `Ok(None)` when the file is missing or holds something else. An
/// error is a file that could not be read at all, which says nothing about what is in it.
fn read_object(file: &Path) -> std::io::Result<Option<Value>> {
    match std::fs::read(file) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok().filter(is_scenario)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The topic as the folder name still tells it: `20261229-1010_how-to-peel-garlic` gives
/// `How to peel garlic`.
fn topic_from_folder(dir: &Path) -> String {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let words = name.split_once('_').map_or(&*name, |(_, slug)| slug);
    let words = words.replace(['-', '_'], " ");
    let mut chars = words.trim().chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// Summarize one job folder. A scenario file that cannot be opened is shown as damaged too, so the
/// video does not vanish; repairing it then says why and changes nothing.
pub fn summarize(dir: &Path, clip_dir: &str) -> Option<JobSummary> {
    let Some(scenario) = read_object(&dir.join("scenario.json")).ok().flatten() else {
        return Some(JobSummary {
            id: dir.file_name()?.to_string_lossy().into_owned(),
            path: dir.to_path_buf(),
            title: topic_from_folder(dir),
            step: Step::Damaged,
            clips_done: 0,
            clips_total: 0,
            thumbnail: thumbnail_of(dir),
            video: None,
            published: false,
            channel: crate::channels::written_id(dir),
            library: crate::channels::library_of(dir),
        });
    };
    let scenes = scenario
        .get("scenes")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);

    // The pipeline always appends an outro clip, even when the scenario has no `outro` block.
    let clips_total = if scenes.is_empty() {
        0
    } else {
        scenes.len() + 1
    };
    let clips_dir = dir.join(clip_dir);
    let clips_done = (1..=clips_total)
        .filter(|i| clips_dir.join(format!("{i:02}.mp4")).is_file())
        .count();

    let written = !scenes.is_empty() && scenes.iter().all(|s| !text_of(s, "narration").is_empty());
    // The legacy gate is `if not data.get("casting_confirmed")`: mirror Python truthiness.
    // The "every visible entity described" half of that gate is kept true by the app itself:
    // `save_scenario` clears the approval and `save_cast` sets it only when
    // nothing is undescribed. Re-implementing the entity lexicon here would drift from
    // `casting.py`; `prepare` re-checks the full gate before it runs.
    let cast_ok = scenario.get("casting_confirmed").is_some_and(truthy);

    // A build that is running or was killed leaves `.assembling.json`; its `video.mp4` may be
    // half-written (the worker undoes it on its next call), so it never counts as done.
    let building = dir.join(".assembling.json").exists();
    let step = if dir.join("video.mp4").is_file() && !building {
        Step::Done
    } else if clips_total > 0 && clips_done == clips_total {
        Step::Assemble
    } else if !written {
        Step::Scenario
    } else if !cast_ok {
        // A brief left over from before the cast gate is not usable: `prepare` and `brief`
        // both refuse to run until the cast is approved, so the job is back at review.
        Step::Quality
    } else if dir.join("BRIEF.md").is_file() {
        Step::Clips
    } else {
        // Also covers a `prepare` that stopped after `timing.json` but before `BRIEF.md`.
        Step::Narration
    };

    let title = match text_of(&scenario, "title") {
        t if t.is_empty() || t == PLACEHOLDER_TITLE => text_of(&scenario, "topic"),
        t => t,
    };
    let thumbnail = thumbnail_of(dir);
    let video = (step == Step::Done).then(|| dir.join("video.mp4"));
    Some(JobSummary {
        id: dir.file_name()?.to_string_lossy().into_owned(),
        path: dir.to_path_buf(),
        title,
        step,
        clips_done,
        clips_total,
        thumbnail,
        channel: crate::channels::written_id(dir),
        library: crate::channels::library_of(dir),
        published: video.is_some() && dir.join("published.json").is_file(),
        video,
    })
}

/// What "Show in Finder" selects for `job`: its video if there is one, else the job folder.
///
/// `None` unless `job` is a folder directly inside `<shorts_root>/output`, after resolving
/// links and `..`, so the UI can never make the shell open an arbitrary path.
pub fn reveal_target(shorts_root: &Path, job: &Path) -> Option<PathBuf> {
    let output = shorts_root.join("output").canonicalize().ok()?;
    let job = job.canonicalize().ok()?;
    if !job.is_dir() || job.parent() != Some(output.as_path()) {
        return None;
    }
    let video = job.join("video.mp4");
    Some(if video.is_file() { video } else { job })
}

/// Copy a job's finished video to `target`, replacing a file there (the save dialog asked).
///
/// The old file is replaced only by a complete copy, so a full disk never costs it, and a link to
/// the video itself cannot empty the video. Refused inside the videos folder, where it could
/// replace a job's own file, and while a build is writing the video.
pub fn copy_video(shorts_root: &Path, job: &Path, target: &Path) -> Result<(), String> {
    let job = job_dir(shorts_root, job)?;
    // The worker's marker (`ASSEMBLY_MARKER`): there from the start of a build to its end.
    if job.join(".assembling.json").exists() {
        return Err("The video is being built. Save the copy when it is done.".into());
    }
    let video = job.join("video.mp4");
    if !video.is_file() {
        return Err("This video is not built yet.".into());
    }
    copy_out(&video, job.parent().unwrap_or(&job), target)
}

/// Copy a finished `file` to `target`, a name with the same ending outside `inside_of`, the folder
/// all such files are in. See [`copy_video`].
pub(crate) fn copy_out(file: &Path, inside_of: &Path, target: &Path) -> Result<(), String> {
    let ending = file.extension().unwrap_or_default();
    if !target
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ending))
    {
        return Err(format!(
            "Give the copy a name that ends in .{}.",
            ending.to_string_lossy()
        ));
    }
    let folder = target
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .ok_or("That folder was not found. Choose another place.")?;
    // Resolved like the target, or the two never match on Windows or behind a link.
    let inside_of = inside_of
        .canonicalize()
        .map_err(|_| "That folder was not found. Choose another place.")?;
    let inside = |path: &Path| path.starts_with(&inside_of);
    // The second check follows a link at the target itself.
    if inside(&folder) || target.canonicalize().is_ok_and(|t| inside(&t)) {
        return Err("Choose a place outside Takeforge's own folder.".into());
    }
    // A new name is written directly: macOS lets the app write the file the user picked in the
    // save dialog, but may ask about any other file in that folder.
    let copied = if target.symlink_metadata().is_err() {
        std::fs::copy(file, target).map(|_| ()).inspect_err(|_| {
            let _ = std::fs::remove_file(target); // half a video helps nobody
        })
    } else {
        replace_with_copy(file, &folder, target)
    };
    copied.map_err(|e| {
        format!("The copy could not be saved there ({e}). Check that the disk is not full, or choose another place.")
    })
}

/// Copy `video` next to `target` under a name nothing has yet, then put it in `target`'s place.
fn replace_with_copy(video: &Path, folder: &Path, target: &Path) -> std::io::Result<()> {
    let mut n = 0;
    let (part, mut file) = loop {
        let part = folder.join(format!(".takeforge-copy-{n}.part"));
        match std::fs::File::create_new(&part) {
            Ok(file) => break (part, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
            Err(e) => return Err(e),
        }
    };
    let written = std::fs::File::open(video)
        .and_then(|mut from| std::io::copy(&mut from, &mut file))
        .and_then(|_| match file.sync_all() {
            // Some network drives cannot do this (25 is ENOTTY; on Windows 1 and 50 say "not
            // supported"); the copy itself is written.
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::Unsupported | std::io::ErrorKind::InvalidInput
                ) || e.raw_os_error() == Some(25)
                    || (cfg!(windows) && matches!(e.raw_os_error(), Some(1 | 50))) =>
            {
                Ok(())
            }
            result => result,
        });
    drop(file); // Windows cannot rename an open file
    written
        .and_then(|()| std::fs::rename(&part, target))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })
}

/// The folder a delete may remove: `job` must be a real folder (not a link) directly inside
/// `<shorts_root>/output` that holds a video (`is_video_folder`), after resolving `..`, so the UI can never
/// make the app remove anything else. Returns the resolved path.
pub fn delete_target(shorts_root: &Path, job: &Path) -> Option<PathBuf> {
    let output = shorts_root.join("output").canonicalize().ok()?;
    if std::fs::symlink_metadata(job)
        .ok()?
        .file_type()
        .is_symlink()
    {
        return None;
    }
    let job = job.canonicalize().ok()?;
    (job.is_dir() && job.parent() == Some(output.as_path()) && is_video_folder(&job)).then_some(job)
}

/// Bytes in a folder, links not followed. Unreadable entries count as 0 (it is only shown).
pub fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

/// The topic a job was made for (`scenario.json`), if it has one.
pub fn topic_of(job: &Path) -> Option<String> {
    let text = std::fs::read_to_string(job.join("scenario.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let topic = value.get("topic")?.as_str()?.trim();
    (!topic.is_empty()).then(|| topic.to_string())
}

pub const TOPIC_LOG: &str = "produced_topics.json";

fn same_topic(entry: &Value, topic: &str) -> bool {
    entry
        .get("topic")
        .and_then(Value::as_str)
        .is_some_and(|t| t.trim().eq_ignore_ascii_case(topic.trim()))
}

/// Similarity (0..1) at or above which a new topic counts as a duplicate of a produced one.
const DUPLICATE_THRESHOLD: f64 = 0.8;

/// Whether `topic` is a duplicate of one of `videos` (entries in the topic log's shape).
pub fn is_known(topic: &str, videos: &[Value]) -> bool {
    takeforge_packs::topics::similar(topic, videos, 1)
        .first()
        .and_then(|m| m["score"].as_f64())
        .is_some_and(|s| s >= DUPLICATE_THRESHOLD)
}

/// The topic log's entries of one channel (`None` = the first). Another channel may make the same
/// topic: its video is another one.
pub fn made_topics(shorts_root: &Path, channel: Option<&str>) -> Vec<Value> {
    let text = std::fs::read_to_string(shorts_root.join(TOPIC_LOG)).unwrap_or_default();
    let mut log = takeforge_packs::topics::parse(&text);
    log.retain(|e| in_channel(shorts_root, channel)(e));
    log
}

/// Whether an entry of the topic log is of `channel`.
fn in_channel(shorts_root: &Path, channel: Option<&str>) -> impl Fn(&Value) -> bool {
    let all = crate::channels::load(shorts_root).unwrap_or_default();
    let id_of = move |id: Option<&str>| crate::channels::pick(&all, id).map(|c| c.id.clone());
    let wanted = id_of(channel);
    move |entry| id_of(entry["channel"].as_str()) == wanted
}

/// Closest produced videos for `topic` and whether it is blocked as a duplicate (the legacy
/// bridge's `duplicates`, now from the pack's topic log code).
pub fn check_topic(
    shorts_root: &Path,
    channel: Option<&str>,
    topic: &str,
) -> Result<Value, String> {
    let topic = topic.trim();
    if topic.is_empty() {
        return Err("Type a topic first.".into());
    }
    let log = made_topics(shorts_root, channel);
    let matches = takeforge_packs::topics::similar(topic, &log, 3);
    let top = matches
        .first()
        .and_then(|m| m.get("score"))
        .and_then(Value::as_f64);
    Ok(serde_json::json!({
        "blocked": top.is_some_and(|s| s >= DUPLICATE_THRESHOLD),
        "threshold": DUPLICATE_THRESHOLD,
        "matches": matches,
    }))
}

/// The folder-name part of a topic: letters and digits, dashes between, at most 50 characters.
pub(crate) fn slug(topic: &str) -> String {
    let mut out = String::new();
    for c in topic.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(50).collect();
    if out.is_empty() {
        "video".into()
    } else {
        out
    }
}

/// Create `<shorts_root>/output/<stamp>_<slug>/scenario.json` holding the empty template. The
/// folder is always new: when the name is taken (two topics alike in their first 50 characters,
/// made in the same minute) `-2`, `-3`, ... is added, so two videos never share a scenario.
/// Refuses a blocked duplicate unless `force`. `stamp` is `YYYYMMDD-HHMM` in local time.
pub fn create_job(
    shorts_root: &Path,
    channel: Option<&str>,
    topic: &str,
    force: bool,
    stamp: &str,
) -> Result<PathBuf, String> {
    let check = check_topic(shorts_root, channel, topic)?;
    if check["blocked"] == true && !force {
        let best = &check["matches"][0];
        let name = ["title", "topic"]
            .iter()
            .filter_map(|k| best[k].as_str())
            .find(|s| !s.is_empty())
            .unwrap_or("");
        return Err(format!("Too similar to an existing video: {name}."));
    }
    let topic = topic.trim();
    let output = shorts_root.join("output");
    let failed = |e: std::io::Error| format!("Could not create the video folder: {e}");
    std::fs::create_dir_all(&output).map_err(failed)?;
    let base = format!("{stamp}_{}", slug(topic));
    // `create_dir` fails on an existing folder, so claiming a name is atomic.
    let job = (1..100)
        .find_map(|n| {
            let name = if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            let dir = output.join(name);
            match std::fs::create_dir(&dir) {
                Ok(()) => Some(Ok(dir)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(failed(e))),
            }
        })
        .ok_or("Too many videos with this name were made this minute. Try again in a minute.")??;
    let file = job.join("scenario.json");
    let body = serde_json::to_string_pretty(&template(topic)).map_err(|e| e.to_string())?;
    std::fs::write(&file, body).map_err(|e| format!("Could not write the scenario: {e}"))?;
    if let Some(id) = channel {
        crate::channels::join(&job, id)?;
    }
    Ok(job)
}

/// The scenario of a video that is not written yet.
fn template(topic: &str) -> Value {
    serde_json::json!({
        "topic": topic,
        "title": "How to ...",
        "title_hashtags": ["#shorts", "#howto"],
        "description": "",
        "hashtags": ["#shorts", "#howto"],
        "thumbnail_hook": ["", "", ""],
        "verified_steps": {"method": "", "steps": [], "tip": ""},
        "review_changes": [],
        "scenes": [{"narration": "", "veo_prompt": ""}],
        "outro": {"narration": "", "veo_prompt": ""},
    })
}

/// `job` as a folder directly inside `<shorts_root>/output` (after resolving `..`), so the screen
/// can never point a write at another place.
pub fn job_dir(shorts_root: &Path, job: &Path) -> Result<PathBuf, String> {
    let output = shorts_root
        .join("output")
        .canonicalize()
        .map_err(|_| "The videos folder does not exist yet.".to_string())?;
    let job = job
        .canonicalize()
        .map_err(|_| "That video folder was not found.".to_string())?;
    if job.is_dir() && job.parent() == Some(output.as_path()) {
        Ok(job)
    } else {
        Err("That video is not in your videos folder.".into())
    }
}

pub(crate) fn read_scenario_file(job: &Path) -> Result<Value, String> {
    let path = job.join("scenario.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("Could not read {}: {e}.", path.display()))?;
    match serde_json::from_str::<Value>(&text) {
        Ok(v @ Value::Object(_)) => Ok(v),
        Ok(_) => Err(format!("{} is damaged: it must hold one JSON object.", path.display())),
        Err(e) => Err(format!(
            "{} is damaged and cannot be read (near line {}). Press Repair on this video in the Library.",
            path.display(),
            e.line()
        )),
    }
}

/// The lint results the screens show: AI-slop findings and video-prompt realism risks.
fn findings(pack: &takeforge_packs::Pack, scenario: &Value) -> (Value, Value) {
    use takeforge_packs::Severity;
    let slop: Vec<Value> = pack
        .lint
        .slop_findings(scenario)
        .into_iter()
        .map(|f| {
            let sev = if f.severity == Severity::Block {
                "block"
            } else {
                "warn"
            };
            serde_json::json!({ "severity": sev, "where": f.place, "message": f.message })
        })
        .collect();
    let realism: Vec<Value> = pack
        .lint
        .lint_scenario_prompts(scenario)
        .into_iter()
        .map(|(w, m)| serde_json::json!({ "where": w, "message": m }))
        .collect();
    (Value::Array(slop), Value::Array(realism))
}

/// The scenario before the last change, kept next to `scenario.json`.
const PREVIOUS: &str = "scenario.prev.json";

/// Where a damaged `<name>.json` of `dir` is kept: `<name>.damaged.json`, or the next free number.
pub(crate) fn free_copy(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let more = (2..100).map(|n| dir.join(format!("{name}.damaged-{n}.json")));
    std::iter::once(dir.join(format!("{name}.damaged.json")))
        .chain(more)
        .find(|f| !f.exists())
        .ok_or_else(|| "There are too many damaged copies in this folder.".into())
}

/// Replace the job's `scenario.json` atomically, keeping the old file as `scenario.prev.json`.
fn write_scenario(job: &Path, scenario: &Value) -> Result<(), String> {
    std::fs::copy(job.join("scenario.json"), job.join(PREVIOUS))
        .map_err(|e| format!("Could not keep the previous scenario: {e}"))?;
    replace_scenario(job, scenario)
}

/// Write the job's `scenario.json` atomically.
fn replace_scenario(job: &Path, scenario: &Value) -> Result<(), String> {
    let file = job.join("scenario.json");
    let tmp = job.join("scenario.json.tmp");
    let body = serde_json::to_string_pretty(scenario).map_err(|e| e.to_string())?;
    let written = std::fs::write(&tmp, body).and_then(|()| std::fs::rename(&tmp, &file));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Could not save the scenario: {e}"));
    }
    Ok(())
}

/// Give a video with a damaged `scenario.json` a readable one: the previous copy, else an empty
/// scenario with the topic of the folder's name. The damaged file is kept as
/// `scenario.damaged.json`, and a scenario that can be read is never touched. Returns whether the
/// previous copy was used.
pub fn repair_scenario(shorts_root: &Path, job: &Path) -> Result<bool, String> {
    let job = job_dir(shorts_root, job)?;
    if !is_video_folder(&job) {
        return Err("That video folder was not found.".into());
    }
    let file = job.join("scenario.json");
    let unread = |e: std::io::Error| format!("Could not read the scenario: {e}");
    if read_object(&file).map_err(unread)?.is_some() {
        return Err("This scenario is not damaged. Press Refresh.".into());
    }
    // Before anything is replaced: an unreadable copy must not cost the user a good one.
    let previous = read_object(&job.join(PREVIOUS)).map_err(unread)?;
    if file.exists() {
        // An earlier damaged file stays too: one of them may be all that is left of the text.
        std::fs::copy(&file, free_copy(&job, "scenario")?)
            .map_err(|e| format!("Could not keep the damaged file: {e}"))?;
    }
    let found = previous.is_some();
    let scenario = previous.unwrap_or_else(|| template(&topic_from_folder(&job)));
    replace_scenario(&job, &scenario)?;
    Ok(found)
}

/// The job's scenario, checked and normalised; a plain-words error when it is not valid yet.
fn load_scenario(pack: &takeforge_packs::Pack, job: &Path) -> Result<Value, String> {
    let current = read_scenario_file(job)?;
    pack.normalize_scenario(&current)
        .map_err(|p| format!("scenario.json is not valid yet: {}", p.join("; ")))
}

/// Quality report: cast status, AI-slop findings and video-prompt realism risks.
pub fn check_job(
    pack: &takeforge_packs::Pack,
    shorts_root: &Path,
    job: &Path,
    hands: &str,
) -> Result<Value, String> {
    let job = job_dir(shorts_root, job)?;
    let scenario = load_scenario(pack, &job)?;
    let (cast_ok, problems) = pack.casting.status(&scenario, hands);
    let (slop, realism) = findings(pack, &scenario);
    let blocking = slop
        .as_array()
        .is_some_and(|l| l.iter().any(|f| f["severity"] == "block"));
    Ok(serde_json::json!({
        "ready": cast_ok && !blocking,
        "cast": { "ok": cast_ok, "problems": problems },
        "slop": slop,
        "realism": realism,
    }))
}

/// The cast cards the user must approve, and the cast's current status.
pub fn cast_entities(
    pack: &takeforge_packs::Pack,
    shorts_root: &Path,
    job: &Path,
    hands: &str,
) -> Result<Value, String> {
    let job = job_dir(shorts_root, job)?;
    Ok(pack.cast_form(&load_scenario(pack, &job)?, hands))
}

/// Write the approved looks into the scenario and approve the cast. Nothing is written when an
/// answer is missing or wrong.
pub fn save_cast(
    pack: &takeforge_packs::Pack,
    shorts_root: &Path,
    job: &Path,
    hands: &str,
    set: &str,
    answers: &Value,
) -> Result<Value, String> {
    let job = job_dir(shorts_root, job)?;
    let data = load_scenario(pack, &job)?;
    let (scenario, bible) = pack.apply_cast(&data, hands, set, answers)?;
    write_scenario(&job, &scenario)?;
    let (ok, problems) = pack.casting.status(&scenario, hands);
    Ok(serde_json::json!({ "job": job, "ok": ok, "problems": problems, "visual_bible": bible }))
}

/// Check a pasted reply and save it as the job's `scenario.json` (the old file stays as
/// `scenario.prev.json`). The job's topic is kept and cast approval is reset, because a new
/// scenario has a new cast to approve.
pub fn save_scenario(
    pack: &takeforge_packs::Pack,
    shorts_root: &Path,
    job: &Path,
    pasted: &str,
) -> Result<Value, String> {
    use takeforge_packs::scenario::{extract_json, topic_mismatch};
    let job = job_dir(shorts_root, job)?;
    let mut data = extract_json(pasted)?;
    let current = read_scenario_file(&job)?;
    let job_topic = current.get("topic").and_then(Value::as_str).unwrap_or("");
    // The models are given the topic in English (`english.rs`), and may answer with it.
    let warning = topic_mismatch(job_topic, &data).filter(|_| {
        crate::english::kept_topic(&job, job_topic)
            .map_or(true, |english| topic_mismatch(&english, &data).is_some())
    });
    if let Some(o) = data.as_object_mut() {
        let topic = if job_topic.is_empty() {
            o.get("topic")
                .cloned()
                .unwrap_or(Value::String(String::new()))
        } else {
            Value::String(job_topic.to_owned())
        };
        o.insert("topic".into(), topic);
        o.shift_remove("casting_confirmed");
    }
    let scenario = pack.normalize_scenario(&data).map_err(|p| {
        format!(
            "The scenario does not fit the required shape: {}",
            p.join("; ")
        )
    })?;
    write_scenario(&job, &scenario)?;
    let (slop, realism) = findings(pack, &scenario);
    Ok(serde_json::json!({
        "job": job, "scenario": scenario, "slop": slop, "realism": realism, "topic_warning": warning,
    }))
}

/// Put the writer's text back where the reviewer changed it: the text at JSON pointer `path` goes
/// from `after` back to `before`, through the same checked save as a pasted scenario (old file
/// kept, cast approval reset). Refused, with nothing written, when that text is no longer `after`
/// (changed since, by hand or by the conversation).
pub fn drop_review_edit(
    pack: &takeforge_packs::Pack,
    shorts_root: &Path,
    job: &Path,
    path: &str,
    before: &str,
    after: &str,
) -> Result<Value, String> {
    let job = job_dir(shorts_root, job)?;
    let mut scenario = read_scenario_file(&job)?;
    match scenario.pointer_mut(path) {
        Some(slot) if slot.as_str() == Some(after) => *slot = Value::String(before.to_owned()),
        _ => {
            return Err(
                "That line has changed since the review, so nothing was dropped. Read the scenario again."
                    .into(),
            )
        }
    }
    save_scenario(pack, shorts_root, &job, &scenario.to_string())
}

/// The reviewer's edits of the last write (TF-00152), kept next to the scenario so the Drop
/// buttons survive closing the screen.
const EDITS_FILE: &str = "review_edits.json";

/// Keep the reviewer's edits of a write; no edits removes the file of an earlier write.
pub fn save_review_edits(shorts_root: &Path, job: &Path, edits: &[Value]) -> Result<(), String> {
    let job = job_dir(shorts_root, job)?;
    let file = job.join(EDITS_FILE);
    let done = if edits.is_empty() {
        std::fs::remove_file(&file).or_else(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(e),
        })
    } else {
        std::fs::write(&file, Value::from(edits.to_vec()).to_string())
    };
    done.map_err(|e| format!("Could not keep the reviewer's edits: {e}."))
}

/// The kept edits whose text is still in the scenario, so a dropped or hand-changed line is not
/// offered again; an unreadable file means none.
fn open_review_edits(job: &Path, scenario: &Value) -> Vec<Value> {
    let kept = std::fs::read_to_string(job.join(EDITS_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok())
        .unwrap_or_default();
    kept.into_iter()
        .filter(|e| {
            let path = e["path"].as_str().unwrap_or_default();
            e["after"].is_string()
                && e["before"].is_string()
                && scenario.pointer(path) == Some(&e["after"])
        })
        .collect()
}

/// The scenario already saved for a job, in the shape `save_scenario` answers with, plus the
/// reviewer's edits that can still be dropped. `scenario` is null while the job has only the
/// template (or a file that is not valid yet).
pub fn saved_scenario(
    pack: &takeforge_packs::Pack,
    shorts_root: &Path,
    job: &Path,
) -> Result<Value, String> {
    let job = job_dir(shorts_root, job)?;
    let current = read_scenario_file(&job)?;
    Ok(match pack.normalize_scenario(&current) {
        Ok(scenario) => {
            let (slop, realism) = findings(pack, &scenario);
            let edits = open_review_edits(&job, &current);
            serde_json::json!({ "job": job, "scenario": scenario, "slop": slop, "realism": realism, "edits": edits })
        }
        Err(_) => {
            serde_json::json!({ "job": job, "scenario": null, "slop": [], "realism": [], "edits": [] })
        }
    })
}

/// The made videos a new scenario of `job` must not repeat. A finished video is in the log itself,
/// and writing its scenario again is not a repeat.
pub fn topics_to_avoid(shorts_root: &Path, job: &Path, topic: &str) -> Vec<Value> {
    let mut log = made_topics(shorts_root, crate::channels::written_id(job).as_deref());
    // `.assembling.json`: a first build that was stopped (see `summarize`).
    if job.join("video.mp4").is_file() && !job.join(".assembling.json").exists() {
        log.retain(|e| !same_topic(e, topic));
    }
    log
}

/// Whether the pipeline's topic log (`produced_topics.json`) lists `topic`.
pub fn topic_logged(shorts_root: &Path, channel: Option<&str>, topic: &str) -> bool {
    made_topics(shorts_root, channel)
        .iter()
        .any(|e| same_topic(e, topic))
}

/// Remove `topic` from the topic log, written as the legacy code writes it (pretty JSON, UTF-8),
/// through a temporary file so a crash never leaves a half-written log. `false` when it was not
/// listed or the log cannot be read (nothing is touched then).
pub fn forget_topic(
    shorts_root: &Path,
    channel: Option<&str>,
    topic: &str,
) -> std::io::Result<bool> {
    let path = shorts_root.join(TOPIC_LOG);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    let Ok(log) = serde_json::from_str::<Vec<Value>>(&text) else {
        return Ok(false);
    };
    let ours = in_channel(shorts_root, channel);
    let kept: Vec<&Value> = log
        .iter()
        .filter(|e| !(same_topic(e, topic) && ours(e)))
        .collect();
    if kept.len() == log.len() {
        return Ok(false);
    }
    let body = serde_json::to_string_pretty(&kept).map_err(std::io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, body)?;
    std::fs::rename(&temp, &path)?;
    Ok(true)
}

/// The clip folder name from the pipeline's `settings.json` (`veo_clip_dir`).
///
/// Only a single plain folder name is accepted, so a hand-edited setting cannot point the scan
/// outside the job folder.
fn clip_dir_name(shorts_root: &Path) -> String {
    std::fs::read_to_string(shorts_root.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|cfg| cfg.get("veo_clip_dir")?.as_str().map(str::to_owned))
        .filter(|name| {
            !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
        })
        .unwrap_or_else(|| DEFAULT_CLIP_DIR.to_owned())
}

/// Python truthiness of a JSON value (`bool(x)` after `json.loads`).
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn text_of(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("takeforge-jobs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("output")).expect("temp dir");
        d
    }

    #[test]
    fn a_new_job_gets_a_folder_named_by_time_and_topic_and_the_template() {
        let root = temp("create");
        let job = create_job(
            &root,
            None,
            "  How to Peel Garlic!  ",
            false,
            "20261221-0930",
        )
        .unwrap();
        assert_eq!(job.file_name().unwrap(), "20261221-0930_how-to-peel-garlic");
        let t: Value =
            serde_json::from_str(&std::fs::read_to_string(job.join("scenario.json")).unwrap())
                .unwrap();
        assert_eq!(t["topic"], "How to Peel Garlic!");
        assert_eq!(t["scenes"].as_array().unwrap().len(), 1);
        // The same name in the same minute gets its own folder; the first video is untouched.
        std::fs::write(job.join("scenario.json"), r#"{"topic":"kept"}"#).unwrap();
        let second =
            create_job(&root, None, "How to Peel Garlic!", false, "20261221-0930").unwrap();
        assert_eq!(
            second.file_name().unwrap(),
            "20261221-0930_how-to-peel-garlic-2"
        );
        assert!(std::fs::read_to_string(job.join("scenario.json"))
            .unwrap()
            .contains("kept"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_duplicate_of_a_logged_topic_is_refused_unless_forced() {
        let root = temp("dup");
        std::fs::write(
            root.join(TOPIC_LOG),
            r#"[{"topic":"How to peel garlic","title":"Peel garlic"}]"#,
        )
        .unwrap();
        let check = check_topic(&root, None, "how to peel garlic").unwrap();
        assert_eq!(check["blocked"], true);
        let err =
            create_job(&root, None, "how to peel garlic", false, "20261221-0930").unwrap_err();
        assert!(
            err.contains("Too similar") && err.contains("Peel garlic"),
            "{err}"
        );
        assert!(create_job(&root, None, "how to peel garlic", true, "20261221-0930").is_ok());
        assert_eq!(
            check_topic(&root, None, "How to boil an egg").unwrap()["blocked"],
            false
        );
        assert!(check_topic(&root, None, "   ").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_finished_video_does_not_block_its_own_new_scenario() {
        let root = temp("avoid");
        let job = create_job(&root, None, "How to peel garlic", false, "20261221-1000").unwrap();
        std::fs::write(
            root.join(TOPIC_LOG),
            r#"[{"topic":"How to peel garlic"},{"topic":"How to boil rice"}]"#,
        )
        .unwrap();
        let avoid = || topics_to_avoid(&root, &job, "How to peel garlic");
        assert_eq!(avoid().len(), 2, "another video made it");
        std::fs::write(job.join("video.mp4"), "v").unwrap();
        assert_eq!(avoid(), [serde_json::json!({"topic": "How to boil rice"})]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn slugs_are_ascii_dashed_and_at_most_fifty_characters() {
        assert_eq!(slug("Çay: nasıl demlenir?"), "ay-nas-l-demlenir");
        assert_eq!(slug("???"), "video");
        assert_eq!(slug(&"a".repeat(80)).len(), 50);
    }

    #[test]
    fn the_cast_is_approved_through_the_form_and_the_report_follows() {
        let root = temp("cast");
        let job = create_job(&root, None, "How to peel garlic", false, "20261221-1000").unwrap();
        let p = pack();
        let reply = REPLY.replace("A hand presses garlic.", "A cat sits by a knife.");
        save_scenario(&p, &root, &job, &reply).unwrap();
        let form = cast_entities(&p, &root, &job, "gloved hands").unwrap();
        assert_eq!(form["ok"], false);
        let report = check_job(&p, &root, &job, "gloved hands").unwrap();
        assert_eq!(report["ready"], false);
        assert_eq!(report["cast"]["ok"], false);
        let err =
            save_cast(&p, &root, &job, "gloved hands", "", &serde_json::json!({})).unwrap_err();
        assert!(err.contains("must decide"), "{err}");
        let before = std::fs::read_to_string(job.join("scenario.json")).unwrap();
        let answers = serde_json::json!({"cat": "a grey cat", "knife": "a steel knife", "garlic": "one garlic bulb"});
        let saved = save_cast(&p, &root, &job, "gloved hands", "", &answers).unwrap();
        assert_eq!(saved["ok"], true);
        assert_ne!(
            std::fs::read_to_string(job.join("scenario.json")).unwrap(),
            before
        );
        assert_eq!(
            check_job(&p, &root, &job, "gloved hands").unwrap()["cast"]["ok"],
            true
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_reviewer_edit_can_be_dropped_once_and_only_while_unchanged() {
        let root = temp("drop");
        let job = create_job(&root, None, "How to peel garlic", false, "20261221-1000").unwrap();
        let p = pack();
        save_scenario(&p, &root, &job, REPLY).unwrap();
        let path = "/scenes/1/narration";
        let out = drop_review_edit(&p, &root, &job, path, "Press it flat.", "Step one.").unwrap();
        assert_eq!(out["scenario"]["scenes"][1]["narration"], "Press it flat.");
        assert!(std::fs::read_to_string(job.join("scenario.prev.json"))
            .unwrap()
            .contains("Step one."));
        // Dropping again (the text is no longer the reviewer's) changes nothing.
        let before = std::fs::read_to_string(job.join("scenario.json")).unwrap();
        let err = drop_review_edit(&p, &root, &job, path, "Other.", "Step one.").unwrap_err();
        assert!(err.contains("changed since"), "{err}");
        assert_eq!(
            std::fs::read_to_string(job.join("scenario.json")).unwrap(),
            before
        );
        assert!(drop_review_edit(&p, &root, &job, "/nowhere", "a", "b").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn kept_edits_come_back_until_dropped() {
        let root = temp("kept-edits");
        let job = create_job(&root, None, "How to peel garlic", false, "20261221-1000").unwrap();
        let p = pack();
        save_scenario(&p, &root, &job, REPLY).unwrap();
        let path = "/scenes/1/narration";
        let edit = |after: &str| serde_json::json!({"path": path, "before": "Press it flat.", "after": after, "reason": "r"});
        // One edit matches the saved text, one does not (the line changed since): only the first shows.
        save_review_edits(&root, &job, &[edit("Step one."), edit("Not in the file.")]).unwrap();
        let shown = saved_scenario(&p, &root, &job).unwrap();
        assert_eq!(shown["edits"].as_array().unwrap().len(), 1);
        assert_eq!(shown["edits"][0]["after"], "Step one.");
        drop_review_edit(&p, &root, &job, path, "Press it flat.", "Step one.").unwrap();
        assert_eq!(
            saved_scenario(&p, &root, &job).unwrap()["edits"],
            serde_json::json!([])
        );
        // A write without edits removes the file; doing it twice is fine.
        save_review_edits(&root, &job, &[]).unwrap();
        save_review_edits(&root, &job, &[]).unwrap();
        assert!(!job.join(EDITS_FILE).exists());
        // A damaged file means no edits, never an error.
        std::fs::write(job.join(EDITS_FILE), "{oops").unwrap();
        assert_eq!(
            saved_scenario(&p, &root, &job).unwrap()["edits"],
            serde_json::json!([])
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn pack() -> takeforge_packs::Pack {
        takeforge_packs::Pack::load(&crate::models::pack_dir()).unwrap()
    }

    const REPLY: &str = r#"Here you go:
```json
{"topic": "something else", "title": "How to peel garlic", "casting_confirmed": true,
 "verified_steps": {"method": "m", "steps": ["a", "b"], "tip": "t"},
 "visual_bible": {"setting": "a kitchen"},
 "scenes": [{"narration": "Hook.", "veo_prompt": "A hand holds garlic."},
            {"narration": "Step one.", "veo_prompt": "A hand presses garlic."},
            {"narration": "Tip.", "veo_prompt": "A hand lifts the skin."}],
 "outro": {"narration": "Follow for more.", "veo_prompt": "A kitchen."}}
```"#;

    #[test]
    fn a_pasted_reply_is_saved_with_the_job_topic_and_the_old_file_kept() {
        let root = temp("save");
        let job = create_job(&root, None, "How to peel garlic", false, "20261221-1000").unwrap();
        let out = save_scenario(&pack(), &root, &job, REPLY).unwrap();
        assert_eq!(out["scenario"]["topic"], "How to peel garlic");
        assert!(out["scenario"].get("casting_confirmed").is_none());
        assert!(out["slop"].is_array() && out["realism"].is_array());
        let saved: Value =
            serde_json::from_str(&std::fs::read_to_string(job.join("scenario.json")).unwrap())
                .unwrap();
        assert_eq!(saved, out["scenario"]);
        let prev = std::fs::read_to_string(job.join("scenario.prev.json")).unwrap();
        assert!(prev.contains("How to ..."));
        assert!(!job.join("scenario.json.tmp").exists());
        let shown = saved_scenario(&pack(), &root, &job).unwrap();
        assert_eq!(shown["scenario"], out["scenario"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_bad_reply_changes_nothing_and_a_template_shows_no_scenario() {
        let root = temp("bad");
        let job = create_job(&root, None, "How to peel garlic", false, "20261221-1000").unwrap();
        let before = std::fs::read_to_string(job.join("scenario.json")).unwrap();
        let err = save_scenario(&pack(), &root, &job, r#"{"scenes": []}"#).unwrap_err();
        assert!(
            err.contains("required shape") && err.contains("scenes"),
            "{err}"
        );
        assert_eq!(
            std::fs::read_to_string(job.join("scenario.json")).unwrap(),
            before
        );
        assert!(!job.join("scenario.prev.json").exists());
        assert!(saved_scenario(&pack(), &root, &job).unwrap()["scenario"].is_null());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_folders_inside_the_videos_folder_are_accepted() {
        let root = temp("scope");
        let job = create_job(&root, None, "How to peel garlic", false, "20261221-1000").unwrap();
        assert!(job_dir(&root, &job).is_ok());
        assert!(job_dir(&root, &root).is_err());
        assert!(job_dir(&root, &root.join("output")).is_err());
        assert!(job_dir(&root, &job.join("..").join("..")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    fn job(root: &Path, id: &str, scenario: &str) -> PathBuf {
        let d = root.join("output").join(id);
        std::fs::create_dir_all(&d).expect("mkdir");
        std::fs::write(d.join("scenario.json"), scenario).expect("write");
        d
    }

    fn touch(path: PathBuf) {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).expect("mkdir");
        }
        std::fs::write(path, "").expect("write");
    }

    /// Two scenes, no `outro` block: the pipeline still needs three clips.
    const WRITTEN: &str = r#"{"topic":"t","title":"How to Poach an Egg",
        "scenes":[{"narration":"a"},{"narration":"b"}]}"#;
    const APPROVED: &str = r#"{"topic":"t","title":"How to Poach an Egg","casting_confirmed":true,
        "scenes":[{"narration":"a"},{"narration":"b"}],"outro":{"narration":"c"}}"#;

    fn step(d: &Path) -> Step {
        summarize(d, DEFAULT_CLIP_DIR).expect("summary").step
    }

    #[test]
    fn a_damaged_scenario_stays_listed_and_is_repaired_from_the_previous_copy() {
        let root = temp("repair");
        let d = job(&root, "20261229-1010_how-to-peel-garlic", APPROVED);
        assert!(repair_scenario(&root, &d).is_err(), "nothing to repair");
        std::fs::write(d.join(PREVIOUS), APPROVED).expect("write");
        std::fs::write(d.join("scenario.json"), &APPROVED[..60]).expect("write");

        let listed = list_jobs(&root).expect("readable");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].step, Step::Damaged);
        assert_eq!(listed[0].title, "How to peel garlic");

        assert_eq!(repair_scenario(&root, &d), Ok(true));
        assert_eq!(step(&d), Step::Narration);
        assert_eq!(
            std::fs::read_to_string(d.join("scenario.damaged.json")).expect("kept"),
            &APPROVED[..60]
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_damaged_scenario_without_a_good_copy_starts_again_with_its_topic() {
        let root = temp("repair-empty");
        let d = job(&root, "20261229-1010_how-to-peel-garlic", "[]");
        std::fs::write(d.join(PREVIOUS), "{").expect("write");
        assert_eq!(repair_scenario(&root, &d), Ok(false));
        assert_eq!(topic_of(&d).as_deref(), Some("How to peel garlic"));
        assert_eq!(step(&d), Step::Scenario);

        // Only the copy is left: still a video, and still repaired and deletable.
        std::fs::remove_file(d.join("scenario.json")).expect("remove");
        std::fs::write(d.join(PREVIOUS), WRITTEN).expect("write");
        assert_eq!(list_jobs(&root).expect("readable")[0].step, Step::Damaged);
        assert!(delete_target(&root, &d).is_some());
        assert_eq!(repair_scenario(&root, &d), Ok(true));
        assert_eq!(step(&d), Step::Quality);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_scenario_of_the_wrong_shape_is_damaged_and_every_damaged_file_is_kept() {
        let root = temp("repair-shape");
        let d = job(&root, "20261229-1010_how-to-peel-garlic", "{}");
        for (n, bad) in ["{}", r#"{"scenes":null}"#, r#"{"topic":"t","scenes":[1]}"#]
            .iter()
            .enumerate()
        {
            std::fs::write(d.join("scenario.json"), bad).expect("write");
            std::fs::write(d.join(PREVIOUS), WRITTEN).expect("write");
            assert_eq!(step(&d), Step::Damaged, "{bad}");
            assert_eq!(repair_scenario(&root, &d), Ok(true), "{bad}");
            let kept = match n {
                0 => d.join("scenario.damaged.json"),
                n => d.join(format!("scenario.damaged-{}.json", n + 1)),
            };
            assert_eq!(&std::fs::read_to_string(kept).expect("kept"), bad);
        }
        // A copy without a title or a topic is no scenario either.
        std::fs::write(d.join("scenario.json"), "{").expect("write");
        std::fs::write(d.join(PREVIOUS), r#"{"scenes":[]}"#).expect("write");
        assert_eq!(repair_scenario(&root, &d), Ok(false));
        assert_eq!(topic_of(&d).as_deref(), Some("How to peel garlic"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn a_scenario_that_cannot_be_opened_stays_listed_and_is_not_replaced() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("repair-locked");
        let d = job(&root, "20261229-1010_how-to-peel-garlic", WRITTEN);
        std::fs::write(d.join(PREVIOUS), WRITTEN).expect("write");
        let mode = |m| std::fs::Permissions::from_mode(m);
        std::fs::set_permissions(d.join("scenario.json"), mode(0o000)).expect("chmod");
        // The administrator can read it all the same.
        if std::fs::read(d.join("scenario.json")).is_err() {
            assert_eq!(list_jobs(&root).expect("readable")[0].step, Step::Damaged);
            assert!(repair_scenario(&root, &d).is_err());
        }
        std::fs::set_permissions(d.join("scenario.json"), mode(0o600)).expect("chmod");
        assert_eq!(step(&d), Step::Quality);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn template_shows_topic_and_scenario_step() {
        let root = temp("template");
        let d = job(
            &root,
            "20261201-0000_a",
            r#"{"topic":"How to poach an egg","title":"How to ...","scenes":[{"narration":""}]}"#,
        );
        let s = summarize(&d, DEFAULT_CLIP_DIR).expect("summary");
        assert_eq!(s.step, Step::Scenario);
        assert_eq!(s.title, "How to poach an egg");
        assert_eq!((s.clips_done, s.clips_total), (0, 2));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn infers_each_step_from_files() {
        let root = temp("steps");
        let d = job(&root, "20261202-0000_b", WRITTEN);
        assert_eq!(step(&d), Step::Quality);

        std::fs::write(d.join("scenario.json"), APPROVED).expect("write");
        assert_eq!(step(&d), Step::Narration);
        touch(d.join("timing.json"));
        assert_eq!(
            step(&d),
            Step::Narration,
            "prepare stopped before the brief"
        );
        touch(d.join("BRIEF.md"));
        let s = summarize(&d, DEFAULT_CLIP_DIR).expect("summary");
        assert_eq!((s.step, s.clips_done, s.clips_total), (Step::Clips, 0, 3));

        touch(d.join("veo_clips/01.mp4"));
        touch(d.join("veo_clips/02.mp4"));
        touch(d.join("veo_clips/extra.mp4"));
        let s = summarize(&d, DEFAULT_CLIP_DIR).expect("summary");
        assert_eq!(
            (s.step, s.clips_done),
            (Step::Clips, 2),
            "only NN.mp4 counts"
        );

        touch(d.join("veo_clips/03.mp4"));
        assert_eq!(step(&d), Step::Assemble);
        touch(d.join("video.mp4"));
        assert_eq!(step(&d), Step::Done);
        touch(d.join("published.json"));
        let s = summarize(&d, DEFAULT_CLIP_DIR).expect("summary");
        assert!(s.published, "a done video marked published");
        touch(d.join(".assembling.json"));
        assert_eq!(step(&d), Step::Assemble, "a half-written video is not done");
        assert!(!summarize(&d, DEFAULT_CLIP_DIR).expect("summary").published);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn stale_brief_without_cast_approval_is_quality() {
        let root = temp("stale");
        let d = job(&root, "20261203-0000_c", WRITTEN);
        touch(d.join("timing.json"));
        touch(d.join("BRIEF.md"));
        assert_eq!(step(&d), Step::Quality);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn honours_clip_dir_setting_but_rejects_paths() {
        let root = temp("clipdir");
        std::fs::write(root.join("settings.json"), r#"{"veo_clip_dir":"clips"}"#).expect("write");
        assert_eq!(clip_dir_name(&root), "clips");
        std::fs::write(root.join("settings.json"), r#"{"veo_clip_dir":"../x"}"#).expect("write");
        assert_eq!(clip_dir_name(&root), DEFAULT_CLIP_DIR);
        std::fs::remove_file(root.join("settings.json")).expect("rm");
        assert_eq!(clip_dir_name(&root), DEFAULT_CLIP_DIR);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn casting_confirmed_follows_python_truthiness() {
        let root = temp("truthy");
        let scenario = |v: &str| {
            format!(
                r#"{{"topic":"t","title":"T","casting_confirmed":{v},"scenes":[{{"narration":"a"}}]}}"#
            )
        };
        for (v, expected) in [
            ("true", Step::Narration),
            ("1", Step::Narration),
            ("\"yes\"", Step::Narration),
            ("false", Step::Quality),
            ("0", Step::Quality),
            ("\"\"", Step::Quality),
            ("null", Step::Quality),
        ] {
            let d = job(&root, "20261204-0000_t", &scenario(v));
            assert_eq!(step(&d), expected, "casting_confirmed = {v}");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_list_is_capped_and_keeps_the_newest() {
        let root = temp("cap");
        for i in 0..=MAX_JOBS {
            job(&root, &format!("20261231-{i:04}_video"), WRITTEN);
        }
        let listed = list_jobs(&root).unwrap();
        assert_eq!(listed.len(), MAX_JOBS);
        assert_eq!(listed[0].id, format!("20261231-{MAX_JOBS:04}_video"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn lists_newest_first_and_skips_non_jobs() {
        let root = temp("list");
        job(&root, "20261201-0000_old", WRITTEN);
        job(&root, "20261205-0000_new", WRITTEN);
        std::fs::create_dir_all(root.join("output/not-a-job")).expect("mkdir");
        let ids: Vec<String> = list_jobs(&root)
            .unwrap()
            .into_iter()
            .map(|j| j.id)
            .collect();
        assert_eq!(ids, ["20261205-0000_new", "20261201-0000_old"]);
        assert_eq!(list_jobs(&root.join("missing")), Some(Vec::new()));
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_the_system_will_not_open_is_not_an_empty_list() {
        use std::os::unix::fs::PermissionsExt;
        let root = temp("denied");
        let output = root.join("output");
        std::fs::set_permissions(&output, std::fs::Permissions::from_mode(0o000)).unwrap();
        let listed = list_jobs(&root);
        // The superuser reads it anyway (some CI containers); there is nothing to check then.
        let refused = std::fs::read_dir(&output).is_err();
        std::fs::set_permissions(&output, std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::fs::remove_dir_all(&root);
        if refused {
            assert_eq!(listed, None);
        }
    }

    #[test]
    fn reports_thumbnail_and_video_when_present() {
        let root = temp("media");
        let d = job(
            &root,
            "20260101-0000_a",
            r#"{"title":"A","scenes":[{"narration":"x"}]}"#,
        );
        let s = summarize(&d, DEFAULT_CLIP_DIR).expect("summary");
        assert_eq!((s.thumbnail, s.video), (None, None));
        touch(d.join("thumbnail_1.png"));
        touch(d.join("video.mp4"));
        let s = summarize(&d, DEFAULT_CLIP_DIR).expect("summary");
        assert_eq!(s.thumbnail, Some(d.join("thumbnail_1.png")));
        assert_eq!(s.video, Some(d.join("video.mp4")));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reveal_only_inside_output() {
        let root = temp("reveal");
        let d = job(&root, "20260101-0000_a", "{}");
        let d = d.canonicalize().expect("canon");
        assert_eq!(reveal_target(&root, &d), Some(d.clone()));
        touch(d.join("video.mp4"));
        assert_eq!(reveal_target(&root, &d), Some(d.join("video.mp4")));
        assert_eq!(reveal_target(&root, &root), None);
        assert_eq!(reveal_target(&root, &d.join("..").join("..")), None);
        assert_eq!(reveal_target(&root, &d.join("video.mp4")), None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn only_a_plain_job_folder_inside_output_may_be_deleted() {
        let root = temp("delete-target");
        let job = job(&root, "20261218-2113_a", "{}");
        assert_eq!(delete_target(&root, &job), job.canonicalize().ok());
        // Outside output/, the output folder itself, `..` tricks and plain folders are refused.
        assert_eq!(delete_target(&root, &root), None);
        assert_eq!(delete_target(&root, &root.join("output")), None);
        assert_eq!(delete_target(&root, &job.join("..").join("..")), None);
        let plain = root.join("output").join("not-a-job");
        std::fs::create_dir_all(&plain).expect("mkdir");
        assert_eq!(delete_target(&root, &plain), None);
        #[cfg(unix)]
        {
            let link = root.join("output").join("link");
            std::os::unix::fs::symlink(&job, &link).expect("symlink");
            assert_eq!(delete_target(&root, &link), None);
        }
    }

    #[test]
    fn a_finished_video_is_copied_only_outside_the_videos_folder() {
        let root = temp("copy-video");
        let job = job(&root, "20261218-2113_a", "{}");
        let out = root.join("My video.mp4");
        assert!(copy_video(&root, &job, &out).is_err(), "not built yet");
        std::fs::write(job.join("video.mp4"), "new").expect("write");
        std::fs::write(&out, "an older, longer file").expect("write");
        copy_video(&root, &job, &out).expect("copied");
        assert_eq!(std::fs::read_to_string(&out).expect("read"), "new");
        // Never over the video itself or another file of a job, also through a link.
        for inside in [
            job.join("video.mp4"),
            job.join("x.mp4"),
            root.join("output/x.mp4"),
        ] {
            assert!(copy_video(&root, &job, &inside).is_err());
        }
        #[cfg(unix)]
        {
            let link = root.join("link.mp4");
            std::os::unix::fs::symlink(job.join("video.mp4"), &link).expect("symlink");
            assert!(copy_video(&root, &job, &link).is_err());
        }
        assert_eq!(
            std::fs::read_to_string(job.join("video.mp4")).expect("read"),
            "new"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // A copy that fails leaves the file that was there. (Root may write anyway.)
            let shut = root.join("shut");
            let mine = shut.join("mine.mp4");
            touch(mine.clone());
            std::fs::write(&mine, "mine").expect("write");
            let mode = |m| {
                std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(m)).expect("chmod");
            };
            mode(0o555);
            if copy_video(&root, &job, &mine).is_err() {
                assert_eq!(std::fs::read_to_string(&mine).expect("read"), "mine");
            }
            mode(0o755);
        }
        // A hard link to the video: replaced, the video keeps its content.
        let hard = root.join("hard.mp4");
        std::fs::hard_link(job.join("video.mp4"), &hard).expect("link");
        copy_video(&root, &job, &hard).expect("copied");
        for file in [&hard, &job.join("video.mp4")] {
            assert_eq!(std::fs::read_to_string(file).expect("read"), "new");
        }
        // A file of the working name is somebody's: it stays, also when it is the video itself.
        let part = root.join(".takeforge-copy-0.part");
        std::fs::hard_link(job.join("video.mp4"), &part).expect("link");
        copy_video(&root, &job, &out).expect("copied");
        for file in [&part, &out, &job.join("video.mp4")] {
            assert_eq!(std::fs::read_to_string(file).expect("read"), "new");
        }
        assert!(!root.join(".takeforge-copy-1.part").exists());
        assert!(copy_video(&root, &job, &root.join("settings.json")).is_err());
        touch(job.join(".assembling.json"));
        assert!(copy_video(&root, &job, &out).is_err(), "being built");
        std::fs::remove_file(job.join(".assembling.json")).expect("remove");
        assert!(copy_video(&root, &root, &out).is_err(), "not a job");
        assert!(copy_video(&root, &job, &root.join("gone/x.mp4")).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_folder_size_adds_up_nested_files() {
        let root = temp("size");
        let job = job(&root, "j", "{}");
        std::fs::write(job.join("a.bin"), [0u8; 100]).expect("write");
        std::fs::create_dir_all(job.join("sub")).expect("mkdir");
        std::fs::write(job.join("sub").join("b.bin"), [0u8; 50]).expect("write");
        assert_eq!(dir_size(&job), 2 + 100 + 50);
    }

    #[test]
    fn a_topic_is_found_and_forgotten_without_touching_the_others() {
        let root = temp("topics");
        let job = job(
            &root,
            "j",
            r#"{"topic": " How to pull a good espresso shot "}"#,
        );
        assert_eq!(
            topic_of(&job).as_deref(),
            Some("How to pull a good espresso shot")
        );
        std::fs::write(
            root.join(TOPIC_LOG),
            r#"[{"topic":"How to froth milk","title":"A"},{"topic":"how to pull a good espresso shot","title":"B"}]"#,
        )
        .expect("write");
        assert!(topic_logged(
            &root,
            None,
            "How to pull a good espresso shot"
        ));
        assert!(forget_topic(&root, None, "How to pull a good espresso shot").expect("forget"));
        let log: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(root.join(TOPIC_LOG)).expect("read"))
                .expect("json");
        assert_eq!(log.len(), 1);
        assert_eq!(log[0]["topic"], "How to froth milk");
        assert!(!topic_logged(
            &root,
            None,
            "How to pull a good espresso shot"
        ));
        // Forgetting a topic that is not listed leaves the file alone.
        assert!(!forget_topic(&root, None, "Something else").expect("forget"));
        assert!(!root.join("produced_topics.json.tmp").exists());
    }
}
