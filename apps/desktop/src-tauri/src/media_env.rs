//! "Install media tools" (TF-00097, M3): Takeforge makes its own Python environment for the
//! media worker and installs the pipeline's libraries into it, with progress on screen.
//!
//! **Owns:** finding a Python 3.12+ on this computer — or, when there is none, downloading a
//! pinned, checksum-verified standalone Python into `<app data>/python-runtime` (TF-00116, M5) —
//! the environment folder (`<app data>/media-env`) and the pinned list
//! (`workers/media/requirements-media.txt`).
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

/// A pinned python-build-standalone release (Astral, MIT; CPython itself PSF) for this computer:
/// file name and SHA-256 from the release's own digests. `None` where none is pinned (Linux).
const RUNTIME_TAG: &str = "20261215";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const RUNTIME: Option<(&str, &str)> = Some((
    "cpython-3.12.16+20261215-aarch64-apple-darwin-install_only_stripped.tar.gz",
    "608715a9847420a9928bdf8d2fb8138b85fdd688880a5f957c25513160597255",
));
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const RUNTIME: Option<(&str, &str)> = Some((
    "cpython-3.12.16+20261215-x86_64-apple-darwin-install_only_stripped.tar.gz",
    "c6383b7e07bfda82bde259e716b1a66b57e794601bc883c4a60a14d5685fa995",
));
#[cfg(all(windows, target_arch = "x86_64"))]
const RUNTIME: Option<(&str, &str)> = Some((
    "cpython-3.12.16+20261215-x86_64-pc-windows-msvc-install_only_stripped.tar.gz",
    "51ce1061f62891598a63d3adefd55d4e6381ac82f2d2dbc7fe352511789831da",
));
#[cfg(not(any(
    all(
        target_os = "macos",
        any(target_arch = "aarch64", target_arch = "x86_64")
    ),
    all(windows, target_arch = "x86_64")
)))]
const RUNTIME: Option<(&str, &str)> = None;

fn runtime_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(env_dir(app)?.with_file_name("python-runtime"))
}

/// The downloaded Python's interpreter inside `dir` (the archive unpacks to `python/`).
fn runtime_python(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join("python").join("python.exe")
    } else {
        dir.join("python").join("bin").join("python3")
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Download the pinned Python into `dir`, check its digest, unpack it with the system's `tar`
/// (macOS and Windows 10+ have one) and return its interpreter. A bad download writes nothing.
async fn download_runtime(dir: &Path, file: &str, digest: &str) -> Result<PathBuf, String> {
    let url = format!(
        "https://github.com/astral-sh/python-build-standalone/releases/download/{RUNTIME_TAG}/{}",
        file.replace('+', "%2B")
    );
    let fail = |e: String| {
        format!(
            "Downloading Python did not finish. Check the internet connection and try again. ({e})"
        )
    };
    let bytes = reqwest::get(&url)
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| fail(e.to_string()))?
        .bytes()
        .await
        .map_err(|e| fail(e.to_string()))?;
    if sha256_hex(&bytes) != digest {
        return Err(fail("the download was damaged".into()));
    }
    let tmp = dir.with_extension("partial");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let archive = tmp.join("python.tar.gz");
    std::fs::write(&archive, &bytes).map_err(|e| e.to_string())?;
    let ok = Command::new("tar")
        .arg("-xzf")
        .arg(&archive)
        .arg("-C")
        .arg(&tmp)
        .status()
        .await
        .is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&archive);
    if !ok || !runtime_python(&tmp).is_file() {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err("The downloaded Python could not be unpacked. Try again.".into());
    }
    let _ = std::fs::remove_dir_all(dir);
    std::fs::rename(&tmp, dir).map_err(|e| e.to_string())?;
    Ok(runtime_python(dir))
}

/// What the Media tools card shows.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaEnv {
    /// Takeforge's own environment's Python, when it is installed.
    pub python: Option<PathBuf>,
    /// The Python 3.12+ an install would start from, if one was found.
    pub base: Option<PathBuf>,
    /// No Python was found, but the install can download one (about 22 MB).
    pub can_download: bool,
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

async fn find_base(app: &AppHandle) -> Option<PathBuf> {
    let own = runtime_python(&runtime_dir(app).ok()?);
    if own.is_file() && is_new_enough(&own).await {
        return Some(own);
    }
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
        base: find_base(&app).await,
        can_download: RUNTIME.is_some(),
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
    (n, of): (u32, u32),
    label: &str,
    program: &Path,
    args: &[&str],
) -> Result<(), String> {
    let send = |line: &str| {
        let _ = app.emit(
            "media-setup",
            json!({ "step": n, "of": of, "label": label, "line": line }),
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
    let found = find_base(&app).await;
    let of = if found.is_some() { 4 } else { 5 };
    let mut n = 0;
    let mut next_step = || {
        n += 1;
        (n, of)
    };
    let base = match (found, RUNTIME) {
        (Some(base), _) => base,
        (None, Some((file, digest))) => {
            let _ = app.emit(
                "media-setup",
                json!({ "step": 1, "of": of, "label": "Downloading Python (about 22 MB)", "line": "" }),
            );
            next_step();
            download_runtime(&runtime_dir(&app)?, file, digest).await?
        }
        (None, None) => {
            return Err("Takeforge needs Python 3.12 or newer on this computer. Install it from python.org, then try again.".into())
        }
    };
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
        next_step(),
        "Making the environment",
        &base,
        &["-m", "venv", &dir_s],
    )
    .await?;
    step(
        &app,
        next_step(),
        "Updating the installer",
        &py,
        &["-m", "pip", "install", "--upgrade", "pip"],
    )
    .await?;
    step(
        &app,
        next_step(),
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
    step(&app, next_step(), "Checking them", &py, &["-c", CHECK]).await?;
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
    fn the_digest_is_lowercase_hex_sha256() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    /// Real download of the pinned Python (network, ~22 MB): `cargo test -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn the_pinned_python_downloads_verifies_and_runs() {
        let Some((file, digest)) = RUNTIME else {
            return;
        };
        let dir = std::env::temp_dir().join("tf-python-runtime-test");
        let py = download_runtime(&dir, file, digest)
            .await
            .expect("download");
        assert!(is_new_enough(&py).await);
        assert!(download_runtime(&dir, file, "0".repeat(64).as_str())
            .await
            .is_err());
        assert!(py.is_file(), "a bad download must not remove the good one");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_environments_python_sits_in_bin_or_scripts() {
        let p = env_python(Path::new("/x/media-env"));
        assert!(p.ends_with("bin/python") || p.ends_with("Scripts/python.exe"));
    }
}
