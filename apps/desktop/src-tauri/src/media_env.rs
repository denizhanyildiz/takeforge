//! "Install media tools" (TF-00097, M3): Takeforge makes its own Python environment for the
//! media worker and installs the pipeline's libraries into it, with progress on screen.
//!
//! **Owns:** finding a Python 3.12+ on this computer, the environment folder
//! (`<app data>/media-env`) and the pinned list (`workers/media/requirements-media.txt`).
//! **Never:** asks the user to type a command, touches a Python it did not create, or runs two
//! installs at once.
//! **Invariants:** a failed step leaves the old Python setting unchanged; the result is only
//! saved once every library imports.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::Serialize;
use serde_json::json;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::AppState;

/// The pinned media libraries, compiled in so the installer never depends on the source tree.
const REQUIREMENTS: &str = include_str!("../../../../workers/media/requirements-media.txt");

/// Where a Python 3.12+ is usually found on macOS (Homebrew, python.org) and Linux.
const PYTHONS: &[&str] = &[
    "/opt/homebrew/bin/python3.13",
    "/opt/homebrew/bin/python3.12",
    "/usr/local/bin/python3.13",
    "/usr/local/bin/python3.12",
    "/Library/Frameworks/Python.framework/Versions/3.13/bin/python3",
    "/Library/Frameworks/Python.framework/Versions/3.12/bin/python3",
    "/usr/bin/python3",
];

/// What the Media tools card shows.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaEnv {
    /// Takeforge's own environment's Python, when it is installed.
    pub python: Option<PathBuf>,
    /// The Python 3.12+ an install would start from, if one was found.
    pub base: Option<PathBuf>,
}

fn env_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("media-env"))
}

/// Where Takeforge's own environment's Python is (or would be).
pub(crate) fn own_python(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(env_python(&env_dir(app)?))
}

fn env_python(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join("Scripts").join("python.exe")
    } else {
        dir.join("bin").join("python")
    }
}

/// True when `python` runs and is at least 3.12.
async fn is_new_enough(python: &Path) -> bool {
    let out = Command::new(python)
        .args(["-c", "import sys; print(sys.version_info >= (3, 12))"])
        .output()
        .await;
    matches!(out, Ok(o) if o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "True")
}

async fn find_base() -> Option<PathBuf> {
    for p in PYTHONS {
        let p = PathBuf::from(p);
        if p.is_file() && is_new_enough(&p).await {
            return Some(p);
        }
    }
    None
}

/// The Media tools card's state.
#[tauri::command]
pub async fn media_env_status(app: AppHandle) -> Result<MediaEnv, String> {
    let python = env_python(&env_dir(&app)?);
    let installed = python.is_file() && env_ready(&python).await;
    Ok(MediaEnv {
        python: installed.then_some(python),
        base: find_base().await,
    })
}

/// The import line that proves the environment can run the pipeline.
const CHECK: &str = "import pydantic, rich, numpy, soundfile, PIL, kokoro, torch";

async fn env_ready(python: &Path) -> bool {
    Command::new(python)
        .args(["-c", CHECK])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .is_ok_and(|s| s.success())
}

/// One install step: run it, send its last output line to the screen, fail with a plain sentence.
async fn step(
    app: &AppHandle,
    n: u32,
    label: &str,
    program: &Path,
    args: &[&str],
) -> Result<(), String> {
    let send = |line: &str| {
        let _ = app.emit(
            "media-setup",
            json!({ "step": n, "of": 4, "label": label, "line": line }),
        );
    };
    send("");
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{label}: could not start Python ({e})."))?;
    // Both pipes are read at the same time: a full stderr pipe would otherwise stall pip.
    let out = async {
        if let Some(out) = child.stdout.take() {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                send(&line);
            }
        }
    };
    let err = async {
        let mut tail = String::new();
        if let Some(err) = child.stderr.take() {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                tail = line;
            }
        }
        tail
    };
    let ((), tail) = tokio::join!(out, err);
    let status = child.wait().await.map_err(|e| format!("{label}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{label} did not finish. Check the internet connection and try again. ({tail})"
        ))
    }
}

/// Make `<app data>/media-env`, install the libraries, check them, and point the worker at it.
#[tauri::command]
pub async fn media_env_install(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<PathBuf, String> {
    let _one = state
        .media_setup
        .try_lock()
        .map_err(|_| "The media tools are already being installed.".to_owned())?;
    let base = find_base().await.ok_or(
        "Takeforge needs Python 3.12 or newer on this computer. Install it from python.org, then try again.",
    )?;
    let dir = env_dir(&app)?;
    let req = dir.with_file_name("media-requirements.txt");
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&req, REQUIREMENTS).map_err(|e| e.to_string())?;
    let dir_s = dir.to_string_lossy().into_owned();
    let req_s = req.to_string_lossy().into_owned();
    let py = env_python(&dir);
    step(
        &app,
        1,
        "Making the environment",
        &base,
        &["-m", "venv", &dir_s],
    )
    .await?;
    step(
        &app,
        2,
        "Updating the installer",
        &py,
        &["-m", "pip", "install", "--upgrade", "pip"],
    )
    .await?;
    step(
        &app,
        3,
        "Installing the media libraries (about 1 GB)",
        &py,
        &[
            "-m",
            "pip",
            "install",
            "--progress-bar",
            "off",
            "-r",
            &req_s,
        ],
    )
    .await?;
    step(&app, 4, "Checking them", &py, &["-c", CHECK]).await?;
    let mut next = state.settings.lock().await.clone();
    next.python = Some(py.clone());
    crate::commands::save_pipeline_settings(app.clone(), app.state::<AppState>(), next).await?;
    Ok(py)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pinned_list_has_the_pipelines_libraries() {
        for lib in [
            "kokoro==",
            "torch==",
            "soundfile==",
            "pillow==",
            "pydantic==",
        ] {
            assert!(REQUIREMENTS.contains(lib), "{lib} missing");
        }
    }

    #[test]
    fn the_environments_python_sits_in_bin_or_scripts() {
        let p = env_python(Path::new("/x/media-env"));
        assert!(p.ends_with("bin/python") || p.ends_with("Scripts/python.exe"));
    }
}
