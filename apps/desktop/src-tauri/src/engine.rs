//! "Create a Takeforge folder" (TF-00098, M3): a fresh engine folder for someone with no legacy
//! `shorts` checkout — default settings, the Poppins font, and empty output/music/voices folders.
//!
//! **Owns:** the template (compiled in from `workers/media/engine-template`) and `create_in`.
//! **Never:** overwrites anything: an existing folder with settings is reused as it is, and an
//! existing folder without them is refused.
//! **Invariants:** voices are fetched by Kokoro on first use and music is optional, so the
//! created folder is enough to build a Short.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, State};

use crate::AppState;

const SETTINGS: &[u8] = include_bytes!("../../../../workers/media/engine-template/settings.json");
const FONT: &[u8] =
    include_bytes!("../../../../workers/media/engine-template/fonts/Poppins-Bold.ttf");
const FONT_LICENCE: &[u8] =
    include_bytes!("../../../../workers/media/engine-template/fonts/OFL.txt");

/// Make (or reuse) the engine folder at `dir`.
pub fn create_in(dir: &Path) -> Result<(), String> {
    if dir.join("settings.json").is_file() {
        return Ok(());
    }
    if dir.exists()
        && std::fs::read_dir(dir)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err(format!(
            "{} already exists and is not a Takeforge folder. Move it, or choose a folder in Details.",
            dir.display()
        ));
    }
    let write = |rel: &str, bytes: &[u8]| {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, bytes)
    };
    (|| -> std::io::Result<()> {
        write("fonts/Poppins-Bold.ttf", FONT)?;
        write("fonts/OFL.txt", FONT_LICENCE)?;
        for sub in ["output", "music", "voices"] {
            std::fs::create_dir_all(dir.join(sub))?;
        }
        // Last, so a half-made folder is never taken for a finished one.
        write("settings.json", SETTINGS)
    })()
    .map_err(|e| format!("Could not make the Takeforge folder: {e}"))
}

/// Create `~/Documents/Takeforge` and point the engine at it, with Takeforge's own media tools
/// when they are installed.
#[tauri::command]
pub async fn engine_create(app: AppHandle, state: State<'_, AppState>) -> Result<PathBuf, String> {
    let home = app.path().home_dir().map_err(|e| e.to_string())?;
    let dir = home.join("Documents").join("Takeforge");
    create_in(&dir)?;
    let mut next = state.settings.lock().await.clone();
    next.shorts_root = Some(dir.clone());
    let own = crate::media_env::own_python(&app)?;
    if own.is_file() {
        next.python = Some(own);
    } else if next.python.is_none() {
        next.python = crate::settings::python_in(&dir);
    }
    crate::commands::save_pipeline_settings(app.clone(), app.state::<AppState>(), next).await?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::create_in;

    #[test]
    fn creates_a_complete_folder_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("tf-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        create_in(&dir).expect("create");
        assert!(dir.join("settings.json").is_file());
        assert!(dir.join("fonts/Poppins-Bold.ttf").is_file());
        assert!(dir.join("output").is_dir());
        std::fs::write(dir.join("settings.json"), "{\"mine\":1}").expect("edit");
        create_in(&dir).expect("reuse");
        assert_eq!(
            std::fs::read_to_string(dir.join("settings.json")).expect("read"),
            "{\"mine\":1}"
        );
        let other = dir.join("output");
        std::fs::write(other.join("x"), "").expect("file");
        assert!(create_in(&other).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
