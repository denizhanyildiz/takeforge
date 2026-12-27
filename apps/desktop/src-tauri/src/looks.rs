//! The visual style of a video (TF-00182): which one the user picked, for every clip prompt.
//!
//! **Owns:** `look.json` in the video's folder (`id` and the style sentence, copied from the pack
//! so a later pack never changes a video that is being made).
//! **Invariant:** no file means the channel's own style, so older videos are as they were.
//! The worker reads the file when it builds the clip prompts (`shorts/brief.py`).

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};
use takeforge_packs::{Look, Pack};
use tauri::State;

use crate::{commands::pipeline_root, jobs, models, AppState};

const LOOK_FILE: &str = "look.json";

/// What the style picker shows.
#[derive(Debug, Serialize)]
pub struct LooksView {
    /// `(id, name)` in the pack's order; the first is the usual one.
    looks: Vec<(String, String)>,
    /// The video's style; the usual one when none was picked or its file is damaged.
    chosen: String,
}

/// Set the look of the video in `job` (already checked to be a video folder).
pub(crate) fn save(looks: &[Look], job: &Path, id: &str) -> Result<(), String> {
    let look = looks
        .iter()
        .find(|l| l.id == id)
        .ok_or("This version does not know that style.")?;
    let file = job.join(LOOK_FILE);
    let failed = |e: std::io::Error| format!("Could not save the style: {e}");
    if look.look.is_empty() {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e)),
            _ => Ok(()),
        };
    }
    let tmp = job.join("look.json.tmp");
    std::fs::write(
        &tmp,
        json!({ "id": look.id, "look": look.look }).to_string(),
    )
    .and_then(|()| std::fs::rename(&tmp, &file))
    .map_err(failed)
}

fn chosen(looks: &[Look], job: &Path) -> String {
    std::fs::read_to_string(job.join(LOOK_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| Some(v.get("id")?.as_str()?.to_owned()))
        .or_else(|| Some(looks.first()?.id.clone()))
        .unwrap_or_default()
}

pub(crate) fn pack_looks() -> Result<Vec<Look>, String> {
    Pack::load(&models::pack_dir())
        .map(|p| p.looks)
        .map_err(|e| format!("The pack could not be loaded: {e}"))
}

/// The styles to choose from, and the one `job` has (none given: the usual one).
#[tauri::command]
pub async fn looks(state: State<'_, AppState>, job: Option<PathBuf>) -> Result<LooksView, String> {
    let job = match job {
        Some(job) => Some(jobs::job_dir(&pipeline_root(&state).await?, &job)?),
        None => None,
    };
    let looks = tauri::async_runtime::spawn_blocking(pack_looks)
        .await
        .map_err(|e| e.to_string())??;
    Ok(LooksView {
        chosen: chosen(&looks, job.as_deref().unwrap_or(Path::new(""))),
        looks: looks.into_iter().map(|l| (l.id, l.name)).collect(),
    })
}

/// Give the video another style. Only prompts made from now on change, never a clip.
#[tauri::command]
pub async fn set_look(
    state: State<'_, AppState>,
    job: PathBuf,
    look: String,
) -> Result<(), String> {
    let job = jobs::job_dir(&pipeline_root(&state).await?, &job)?;
    tauri::async_runtime::spawn_blocking(move || save(&pack_looks()?, &job, &look))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::{chosen, pack_looks, save, LOOK_FILE};

    #[test]
    fn a_look_is_kept_with_the_video_and_the_usual_one_leaves_no_file() {
        let job = std::env::temp_dir().join(format!("takeforge-look-{}", std::process::id()));
        std::fs::create_dir_all(&job).expect("dir");
        let looks = pack_looks().expect("pack");
        assert_eq!(chosen(&looks, &job), "photorealistic");
        save(&looks, &job, "anime").expect("save");
        assert_eq!(chosen(&looks, &job), "anime");
        let text = std::fs::read_to_string(job.join(LOOK_FILE)).expect("file");
        assert!(text.contains("cel shading"));
        assert!(save(&looks, &job, "../x").is_err());
        assert_eq!(chosen(&looks, &job), "anime");
        save(&looks, &job, "photorealistic").expect("usual");
        save(&looks, &job, "photorealistic").expect("again");
        assert!(!job.join(LOOK_FILE).exists());
        std::fs::write(job.join(LOOK_FILE), "{").expect("damage");
        assert_eq!(chosen(&looks, &job), "photorealistic");
        let _ = std::fs::remove_dir_all(&job);
    }
}
