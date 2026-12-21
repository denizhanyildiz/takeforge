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
}

/// Cover pictures the legacy pipeline may write, in order of preference.
const THUMBNAILS: [&str; 4] = [
    "thumbnail_1.png",
    "thumbnail.png",
    "thumbnail_1.jpg",
    "thumbnail.jpg",
];

/// List the jobs of the pipeline at `shorts_root`, newest first.
///
/// A missing or unreadable output folder is an empty list, not an error: a fresh pipeline simply
/// has no videos yet. Folders whose `scenario.json` cannot be parsed are skipped.
pub fn list_jobs(shorts_root: &Path) -> Vec<JobSummary> {
    let output_dir = shorts_root.join("output");
    let clip_dir = clip_dir_name(shorts_root);
    let Ok(entries) = std::fs::read_dir(&output_dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join("scenario.json").is_file())
        .collect();
    // Folder names start with a sortable timestamp, so name order is creation order.
    dirs.sort_unstable_by(|a, b| b.file_name().cmp(&a.file_name()));
    // Cap after skipping unreadable scenarios, so broken folders never push real jobs out of
    // the list. `take` stops reading folders once the cap is reached.
    dirs.iter()
        .filter_map(|d| summarize(d, &clip_dir))
        .take(MAX_JOBS)
        .collect()
}

/// Summarize one job folder; `None` if its scenario cannot be read.
pub fn summarize(dir: &Path, clip_dir: &str) -> Option<JobSummary> {
    let text = std::fs::read_to_string(dir.join("scenario.json")).ok()?;
    let scenario: Value = serde_json::from_str(&text).ok()?;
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
    // `shorts.save_scenario` clears the approval and `shorts.save_cast` sets it only when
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
    let thumbnail = THUMBNAILS
        .iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file());
    let video = (step == Step::Done).then(|| dir.join("video.mp4"));
    Some(JobSummary {
        id: dir.file_name()?.to_string_lossy().into_owned(),
        path: dir.to_path_buf(),
        title,
        step,
        clips_done,
        clips_total,
        thumbnail,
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

/// The folder a delete may remove: `job` must be a real folder (not a link) directly inside
/// `<shorts_root>/output` that holds a `scenario.json`, after resolving `..`, so the UI can never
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
    (job.is_dir() && job.parent() == Some(output.as_path()) && job.join("scenario.json").is_file())
        .then_some(job)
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

const TOPIC_LOG: &str = "produced_topics.json";

fn same_topic(entry: &Value, topic: &str) -> bool {
    entry
        .get("topic")
        .and_then(Value::as_str)
        .is_some_and(|t| t.trim().eq_ignore_ascii_case(topic.trim()))
}

/// Similarity (0..1) at or above which a new topic counts as a duplicate of a produced one.
const DUPLICATE_THRESHOLD: f64 = 0.8;

/// Closest produced videos for `topic` and whether it is blocked as a duplicate (the legacy
/// bridge's `duplicates`, now from the pack's topic log code).
pub fn check_topic(shorts_root: &Path, topic: &str) -> Result<Value, String> {
    let topic = topic.trim();
    if topic.is_empty() {
        return Err("Type a topic first.".into());
    }
    let log = std::fs::read_to_string(shorts_root.join(TOPIC_LOG))
        .map(|t| takeforge_packs::topics::parse(&t))
        .unwrap_or_default();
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
fn slug(topic: &str) -> String {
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

/// Create `<shorts_root>/output/<stamp>_<slug>/scenario.json` holding the empty template, unless
/// a scenario is already there. Refuses a blocked duplicate unless `force`. `stamp` is
/// `YYYYMMDD-HHMM` in local time.
pub fn create_job(
    shorts_root: &Path,
    topic: &str,
    force: bool,
    stamp: &str,
) -> Result<PathBuf, String> {
    let check = check_topic(shorts_root, topic)?;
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
    let job = shorts_root
        .join("output")
        .join(format!("{stamp}_{}", slug(topic)));
    std::fs::create_dir_all(&job).map_err(|e| format!("Could not create the video folder: {e}"))?;
    let file = job.join("scenario.json");
    if !file.exists() {
        let template = serde_json::json!({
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
        });
        let body = serde_json::to_string_pretty(&template).map_err(|e| e.to_string())?;
        std::fs::write(&file, body).map_err(|e| format!("Could not write the scenario: {e}"))?;
    }
    Ok(job)
}

/// Whether the pipeline's topic log (`produced_topics.json`) lists `topic`.
pub fn topic_logged(shorts_root: &Path, topic: &str) -> bool {
    std::fs::read_to_string(shorts_root.join(TOPIC_LOG))
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok())
        .is_some_and(|log| log.iter().any(|e| same_topic(e, topic)))
}

/// Remove `topic` from the topic log, written as the legacy code writes it (pretty JSON, UTF-8),
/// through a temporary file so a crash never leaves a half-written log. `false` when it was not
/// listed or the log cannot be read (nothing is touched then).
pub fn forget_topic(shorts_root: &Path, topic: &str) -> std::io::Result<bool> {
    let path = shorts_root.join(TOPIC_LOG);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    let Ok(log) = serde_json::from_str::<Vec<Value>>(&text) else {
        return Ok(false);
    };
    let kept: Vec<&Value> = log.iter().filter(|e| !same_topic(e, topic)).collect();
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
        let job = create_job(&root, "  How to Peel Garlic!  ", false, "20261221-0930").unwrap();
        assert_eq!(job.file_name().unwrap(), "20261221-0930_how-to-peel-garlic");
        let t: Value =
            serde_json::from_str(&std::fs::read_to_string(job.join("scenario.json")).unwrap())
                .unwrap();
        assert_eq!(t["topic"], "How to Peel Garlic!");
        assert_eq!(t["scenes"].as_array().unwrap().len(), 1);
        // Creating again keeps what is already written.
        std::fs::write(job.join("scenario.json"), r#"{"topic":"kept"}"#).unwrap();
        create_job(&root, "How to Peel Garlic!", false, "20261221-0930").unwrap();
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
        let check = check_topic(&root, "how to peel garlic").unwrap();
        assert_eq!(check["blocked"], true);
        let err = create_job(&root, "how to peel garlic", false, "20261221-0930").unwrap_err();
        assert!(
            err.contains("Too similar") && err.contains("Peel garlic"),
            "{err}"
        );
        assert!(create_job(&root, "how to peel garlic", true, "20261221-0930").is_ok());
        assert_eq!(
            check_topic(&root, "How to boil an egg").unwrap()["blocked"],
            false
        );
        assert!(check_topic(&root, "   ").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn slugs_are_ascii_dashed_and_at_most_fifty_characters() {
        assert_eq!(slug("Çay: nasıl demlenir?"), "ay-nas-l-demlenir");
        assert_eq!(slug("???"), "video");
        assert_eq!(slug(&"a".repeat(80)).len(), 50);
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
    fn cap_applies_after_skipping_broken_jobs() {
        let root = temp("cap");
        // MAX_JOBS broken folders newer than one real job: the real job must still be listed.
        for i in 0..MAX_JOBS {
            job(&root, &format!("20261231-{i:04}_broken"), "{not json");
        }
        job(&root, "20261201-0000_real", WRITTEN);
        let ids: Vec<String> = list_jobs(&root).into_iter().map(|j| j.id).collect();
        assert_eq!(ids, ["20261201-0000_real"]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn lists_newest_first_and_skips_non_jobs() {
        let root = temp("list");
        job(&root, "20261201-0000_old", WRITTEN);
        job(&root, "20261205-0000_new", WRITTEN);
        job(&root, "20261203-0000_broken", "{not json");
        std::fs::create_dir_all(root.join("output/not-a-job")).expect("mkdir");
        let ids: Vec<String> = list_jobs(&root).into_iter().map(|j| j.id).collect();
        assert_eq!(ids, ["20261205-0000_new", "20261201-0000_old"]);
        assert!(list_jobs(&root.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(root);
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
        assert!(topic_logged(&root, "How to pull a good espresso shot"));
        assert!(forget_topic(&root, "How to pull a good espresso shot").expect("forget"));
        let log: Vec<Value> =
            serde_json::from_str(&std::fs::read_to_string(root.join(TOPIC_LOG)).expect("read"))
                .expect("json");
        assert_eq!(log.len(), 1);
        assert_eq!(log[0]["topic"], "How to froth milk");
        assert!(!topic_logged(&root, "How to pull a good espresso shot"));
        // Forgetting a topic that is not listed leaves the file alone.
        assert!(!forget_topic(&root, "Something else").expect("forget"));
        assert!(!root.join("produced_topics.json.tmp").exists());
    }
}
