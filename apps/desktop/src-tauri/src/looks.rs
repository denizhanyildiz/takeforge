//! What the user picks per video: its visual style (TF-00182) and its language (TF-00183).
//!
//! **Owns:** `look.json` (`id` and the style sentence) and `language.json` (the pack's record) in
//! the video's folder, copied from the pack so a later pack never changes a video being made.
//! **Invariant:** no file means the channel's own style and English, so older videos are as they
//! were. The worker reads both (`shorts/brief.py`, `shorts/language.py`).

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};
use takeforge_packs::Pack;
use tauri::State;

use crate::{commands::pipeline_root, jobs, models, AppState};

const LOOK_FILE: &str = "look.json";
const LANGUAGE_FILE: &str = "language.json";

/// What the style and the language pickers show: `(id, name)` in the pack's order (the first is
/// the usual one), and what the video has; the usual one when nothing was picked or the file is
/// damaged.
#[derive(Debug, Serialize)]
pub struct LooksView {
    looks: Vec<(String, String)>,
    chosen: String,
    languages: Vec<(String, String)>,
    language: String,
}

/// Write `file` in the video's folder, or remove it for the usual choice (`None`).
fn put(job: &Path, file: &str, value: Option<Value>) -> Result<(), String> {
    let target = job.join(file);
    let failed = |e: std::io::Error| format!("Could not save the choice: {e}");
    let Some(value) = value else {
        return match std::fs::remove_file(&target) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e)),
            _ => Ok(()),
        };
    };
    let tmp = job.join(format!("{file}.tmp"));
    std::fs::write(&tmp, value.to_string())
        .and_then(|()| std::fs::rename(&tmp, &target))
        .map_err(failed)
}

/// The id in `file` of the video's folder.
fn picked(job: &Path, file: &str) -> Option<String> {
    let text = std::fs::read_to_string(job.join(file)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    Some(value.get("id")?.as_str()?.to_owned())
}

/// Set the look of the video in `job` (already checked to be a video folder).
pub(crate) fn save_look(pack: &Pack, job: &Path, id: &str) -> Result<(), String> {
    let look = pack.looks.iter().find(|l| l.id == id);
    let look = look.ok_or("This version does not know that style.")?;
    let own = !look.look.is_empty();
    let record = own.then(|| json!({ "id": look.id, "look": look.look }));
    put(job, LOOK_FILE, record)
}

/// Set the language of the video in `job` (already checked to be a video folder).
pub(crate) fn save_language(pack: &Pack, job: &Path, id: &str) -> Result<(), String> {
    let at = pack.languages.iter().position(|l| l.id == id);
    let at = at.ok_or("This version does not know that language.")?;
    put(
        job,
        LANGUAGE_FILE,
        (at > 0).then(|| json!(pack.languages[at])),
    )
}

pub(crate) fn load_pack() -> Result<Pack, String> {
    Pack::load(&models::pack_dir()).map_err(|e| format!("The pack could not be loaded: {e}"))
}

/// The pack with its rules and checks set to the language and the channel of the video in `job`.
pub(crate) fn pack_for(job: &Path) -> Result<Pack, String> {
    let mut pack = load_pack()?;
    if let Some(id) = picked(job, LANGUAGE_FILE) {
        pack.speak(&id)
            .map_err(|e| format!("The pack could not be loaded: {e}"))?;
    }
    if let Some(channel) = crate::channels::brief_of(job) {
        pack.for_channel(&channel);
    }
    Ok(pack)
}

fn view(pack: Pack, job: Option<&Path>) -> LooksView {
    let first = |ids: &[(String, String)]| ids.first().map(|i| i.0.clone()).unwrap_or_default();
    let looks: Vec<_> = pack.looks.into_iter().map(|l| (l.id, l.name)).collect();
    let languages: Vec<_> = pack.languages.into_iter().map(|l| (l.id, l.name)).collect();
    let of = |file| job.and_then(|job| picked(job, file));
    LooksView {
        chosen: of(LOOK_FILE).unwrap_or_else(|| first(&looks)),
        language: of(LANGUAGE_FILE).unwrap_or_else(|| first(&languages)),
        looks,
        languages,
    }
}

/// The styles and languages to choose from, and those `job` has (none given: the usual ones).
#[tauri::command]
pub async fn looks(state: State<'_, AppState>, job: Option<PathBuf>) -> Result<LooksView, String> {
    let job = match job {
        Some(job) => Some(jobs::job_dir(&pipeline_root(&state).await?, &job)?),
        None => None,
    };
    tauri::async_runtime::spawn_blocking(move || Ok(view(load_pack()?, job.as_deref())))
        .await
        .map_err(|e| e.to_string())?
}

/// Give the video another style. Only prompts made from now on change, never a clip.
#[tauri::command]
pub async fn set_look(
    state: State<'_, AppState>,
    job: PathBuf,
    look: String,
) -> Result<(), String> {
    let job = jobs::job_dir(&pipeline_root(&state).await?, &job)?;
    tauri::async_runtime::spawn_blocking(move || save_look(&load_pack()?, &job, &look))
        .await
        .map_err(|e| e.to_string())?
}

/// Give the video another language. A text or recording that exists stays as it is.
#[tauri::command]
pub async fn set_language(
    state: State<'_, AppState>,
    job: PathBuf,
    language: String,
) -> Result<(), String> {
    let job = jobs::job_dir(&pipeline_root(&state).await?, &job)?;
    tauri::async_runtime::spawn_blocking(move || save_language(&load_pack()?, &job, &language))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::{load_pack, pack_for, save_language, save_look, view, LANGUAGE_FILE, LOOK_FILE};

    #[test]
    fn choices_are_kept_with_the_video_and_the_usual_ones_leave_no_file() {
        let job = std::env::temp_dir().join(format!("takeforge-look-{}", std::process::id()));
        std::fs::create_dir_all(&job).expect("dir");
        let pack = load_pack().expect("pack");
        let has = || {
            let v = view(load_pack().expect("pack"), Some(&job));
            (v.chosen, v.language)
        };
        let is = |look: &str, language: &str| (look.to_owned(), language.to_owned());
        assert_eq!(has(), is("photorealistic", "en"));
        save_look(&pack, &job, "anime").expect("save");
        save_language(&pack, &job, "tr").expect("save");
        assert_eq!(has(), is("anime", "tr"));
        let read = |f| std::fs::read_to_string(job.join(f)).expect("file");
        assert!(read(LOOK_FILE).contains("cel shading"));
        assert!(read(LANGUAGE_FILE).contains("BEĞEN VE ABONE OL"));
        let spoken = pack_for(&job).expect("pack");
        assert!(spoken.handoff_prompt("x").contains("video: Turkish."));
        assert!(save_look(&pack, &job, "../x").is_err());
        assert!(save_language(&pack, &job, "xx").is_err());
        assert_eq!(has(), is("anime", "tr"));
        for _ in 0..2 {
            save_look(&pack, &job, "photorealistic").expect("usual");
            save_language(&pack, &job, "en").expect("usual");
        }
        assert!(!job.join(LOOK_FILE).exists() && !job.join(LANGUAGE_FILE).exists());
        std::fs::write(job.join(LANGUAGE_FILE), "{").expect("damage");
        assert_eq!(has(), is("photorealistic", "en"));
        assert!(pack_for(&job).is_ok());
        let _ = std::fs::remove_dir_all(&job);
    }
}
