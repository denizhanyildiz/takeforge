//! Gemini inside Takeforge (TF-00085): the Gemini web app in an app window, and its downloads
//! handed to the Clips stage for the scene the user is making.
//!
//! **Owns:** the `gemini` window, where its downloads go, and which scene a download is for.
//! **Never:** types into, clicks or reads Gemini's page (its terms; it would break on every UI
//! change): the user drives it. The page gets no IPC: capabilities name only `main`.
//! **Invariants:** a download lands in the app's cache folder under a plain file name and is then
//! imported by the Clips stage exactly like a file the user chose (same checks, same worker).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::webview::DownloadEvent;
use tauri::{AppHandle, Emitter, Manager, State, Url, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "gemini";
const URL: &str = "https://gemini.google.com/app";
/// Google refuses sign-in from pages that look like an embedded web view; the system Safari's
/// user agent is what this WebKit view really is.
const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

/// The scene the next download belongs to, and the file a running download is written to.
#[derive(Default)]
pub struct GeminiState(Mutex<Armed>);

#[derive(Default)]
struct Armed {
    target: Option<Target>,
    // shortcut: one download at a time (one scene per chat); a map by URL if Gemini ever overlaps them.
    file: Option<PathBuf>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Target {
    job: String,
    scene: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Downloaded {
    job: String,
    scene: u32,
    path: String,
}

/// A plain, unique file name in `dir` for a download Gemini called `suggested`.
fn destination(dir: &Path, suggested: Option<&str>, stamp: u128) -> PathBuf {
    let stem: String = suggested
        .and_then(|s| Path::new(s).file_stem()?.to_str().map(str::to_owned))
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(60)
        .collect();
    let ext = suggested
        .and_then(|s| Path::new(s).extension()?.to_str())
        .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()) && e.len() <= 5)
        .unwrap_or("mp4");
    let stem = if stem.is_empty() { "gemini" } else { &stem };
    dir.join(format!("{stem}-{stamp}.{ext}"))
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

/// Open (or bring forward) the Gemini window. With `job` and `scene`, the next download from it
/// is imported onto that scene's card.
#[tauri::command]
pub fn gemini_open(
    app: AppHandle,
    state: State<'_, GeminiState>,
    job: Option<String>,
    scene: Option<u32>,
) -> Result<(), String> {
    if let Ok(mut armed) = state.0.lock() {
        armed.target = job.zip(scene).map(|(job, scene)| Target { job, scene });
    }
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.unminimize();
        return window.set_focus().map_err(|e| e.to_string());
    }
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("gemini-downloads");
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not prepare the downloads folder: {e}"))?;
    let url = Url::parse(URL).map_err(|e| e.to_string())?;
    let events = app.clone();
    WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::External(url))
        .title("Gemini — Takeforge")
        .inner_size(1100.0, 900.0)
        .user_agent(SAFARI_UA)
        .on_download(move |_, event| {
            let state = events.state::<GeminiState>();
            let Ok(mut armed) = state.0.lock() else {
                return false;
            };
            match event {
                DownloadEvent::Requested {
                    url,
                    destination: dest,
                } => {
                    let suggested = dest
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(str::to_owned)
                        .or_else(|| url.path_segments()?.next_back().map(str::to_owned));
                    *dest = destination(&dir, suggested.as_deref(), now_ms());
                    armed.file = Some(dest.clone());
                    true
                }
                DownloadEvent::Finished { path, success, .. } => {
                    // macOS never reports the path; the one chosen above is where it went.
                    let file = path.or_else(|| armed.file.take());
                    // One download per press of "Make in Gemini": a later one must not replace this
                    // scene. A failed download keeps the scene so the user can just download again.
                    let target = if success { armed.target.take() } else { None };
                    drop(armed);
                    let (event, payload) = match (file, target) {
                        _ if !success => (
                            "gemini-download-failed",
                            serde_json::json!("The download from Gemini did not finish. Download it again."),
                        ),
                        (Some(file), Some(t)) => (
                            "gemini-download",
                            serde_json::json!(Downloaded {
                                job: t.job,
                                scene: t.scene,
                                path: file.to_string_lossy().into_owned(),
                            }),
                        ),
                        _ => (
                            "gemini-download-failed",
                            serde_json::json!("The download was saved but not added to a scene. Press Make in Gemini on the scene first, then download again."),
                        ),
                    };
                    let _ = events.emit_to("main", event, payload);
                    if let Some(main) = events.get_webview_window("main") {
                        let _ = main.set_focus();
                    }
                    true
                }
                _ => true,
            }
        })
        .build()
        .map_err(|e| format!("Could not open Gemini: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::destination;
    use std::path::Path;

    #[test]
    fn downloads_get_a_plain_unique_name_in_the_folder() {
        let dir = Path::new("/d");
        assert_eq!(
            destination(dir, Some("Veo clip (1).mp4"), 7),
            Path::new("/d/Veoclip1-7.mp4")
        );
        assert_eq!(destination(dir, None, 7), Path::new("/d/gemini-7.mp4"));
        assert_eq!(
            destination(dir, Some("../../x.sh;rm"), 7),
            Path::new("/d/x-7.mp4")
        );
    }
}
