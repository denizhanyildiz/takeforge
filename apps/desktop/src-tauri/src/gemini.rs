//! Video models inside Takeforge (TF-00085, TF-00092): the chosen video service's web app
//! (Gemini, Flow, Sora, Runway, Luma, Kling) in an app window or a browser, and the window's
//! downloads handed to the Clips stage for the scene the user is making. (The module keeps its
//! first name, `gemini`, as do its commands.)
//!
//! **Owns:** the `gemini` window, where its downloads go, and which scene a download is for.
//! **Never:** types into, clicks or reads Gemini's page (its terms; it would break on every UI
//! change): the user drives it. The page gets no IPC: capabilities name only `main`.
//! **Invariants:** a download lands in the app's cache folder under a plain file name and is then
//! imported by the Clips stage exactly like a file the user chose (same checks, same worker). It is
//! removed once a scene has it; one that never reached a scene is removed after [`KEEP`].

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use tauri::webview::DownloadEvent;
use tauri::{AppHandle, Emitter, Manager, State, Url, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "gemini";
/// The video services offered: id, name shown, web app address. The user signs in to each with
/// their own account; Takeforge only opens the page.
const SERVICES: [(&str, &str, &str); 6] = [
    ("gemini", "Gemini (Veo)", "https://gemini.google.com/app"),
    (
        "flow",
        "Google Flow (Veo)",
        "https://labs.google/fx/tools/flow",
    ),
    ("sora", "Sora (ChatGPT)", "https://sora.chatgpt.com"),
    ("runway", "Runway", "https://app.runwayml.com"),
    (
        "luma",
        "Luma Dream Machine",
        "https://dream-machine.lumalabs.ai",
    ),
    ("kling", "Kling", "https://app.klingai.com"),
];

/// The service for `id`; an unknown or missing id is Gemini.
fn service(id: Option<&str>) -> (&'static str, &'static str) {
    SERVICES
        .iter()
        .find(|s| Some(s.0) == id)
        .map_or((SERVICES[0].1, SERVICES[0].2), |s| (s.1, s.2))
}

/// The video services, in menu order.
#[tauri::command]
pub fn video_services() -> Vec<Browser> {
    SERVICES
        .iter()
        .map(|s| Browser {
            id: s.0.into(),
            label: s.1.into(),
        })
        .collect()
}
/// Google refuses sign-in from pages that look like an embedded web view; the system Safari's
/// user agent is what this WebKit view really is.
const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

/// How long a download that was not added to a scene stays, so it can still be added by hand.
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

fn downloads_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("gemini-downloads"))
}

/// Remove `file` if it is a download of the video window; any other file is the user's own.
pub fn forget_download(app: &AppHandle, file: &Path) {
    if let Ok(dir) = downloads_dir(app) {
        remove_from(&dir, file);
    }
}

fn remove_from(dir: &Path, file: &Path) {
    let inside = file.parent().and_then(|p| p.canonicalize().ok()) == dir.canonicalize().ok();
    if inside && dir.is_dir() {
        // Best effort: what stays is removed with the old ones.
        let _ = std::fs::remove_file(file);
    }
}

/// Remove the downloads no scene took, off the main thread. Called once, when the app starts.
pub fn clean_downloads(app: &AppHandle) {
    if let Ok(dir) = downloads_dir(app) {
        std::thread::spawn(move || remove_old(&dir, SystemTime::now()));
    }
}

fn remove_old(dir: &Path, now: SystemTime) {
    if dir.is_symlink() {
        return; // not the folder this app made
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry.metadata().is_ok_and(|m| {
            let age = m.modified().ok().and_then(|t| now.duration_since(t).ok());
            m.is_file() && age.is_some_and(|a| a > KEEP)
        });
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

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

/// Where Gemini opens: Takeforge's own window (downloads come onto the scene by themselves),
/// the default browser, or one of these browsers when it is installed (macOS).
const BROWSERS: [&str; 8] = [
    "Safari",
    "Google Chrome",
    "Arc",
    "Firefox",
    "Microsoft Edge",
    "Brave Browser",
    "Opera",
    "Vivaldi",
];

/// One place Gemini can open in.
#[derive(Serialize)]
pub struct Browser {
    id: String,
    label: String,
}

/// The installed browsers, after "In Takeforge" and "Default browser". Elsewhere than macOS only
/// the default browser can be named (shortcut: Windows/Linux browser detection when asked for).
#[tauri::command]
pub fn gemini_browsers() -> Vec<Browser> {
    let mut out = vec![
        Browser {
            id: "takeforge".into(),
            label: "In Takeforge".into(),
        },
        Browser {
            id: "default".into(),
            label: "Default browser".into(),
        },
    ];
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for name in BROWSERS {
            let app = format!("{name}.app");
            let found = Path::new("/Applications").join(&app).exists()
                || home
                    .as_ref()
                    .is_some_and(|h| h.join("Applications").join(&app).exists());
            if found {
                out.push(Browser {
                    id: name.into(),
                    label: name.into(),
                });
            }
        }
    }
    out
}

/// Open Gemini where the user chose (`browser`: an id from [`gemini_browsers`]; none means
/// Takeforge's window). In Takeforge's window, with `job` and `scene`, the next download is
/// imported onto that scene's card; another browser's downloads are dropped by hand.
#[tauri::command]
pub fn gemini_open(
    app: AppHandle,
    state: State<'_, GeminiState>,
    job: Option<String>,
    scene: Option<u32>,
    browser: Option<String>,
    service: Option<String>,
) -> Result<(), String> {
    let (name, url) = self::service(service.as_deref());
    match browser.as_deref() {
        None | Some("takeforge") => {}
        Some("default") => {
            return crate::commands::open_url(url)
                .map_err(|e| format!("Could not open {name} in your browser: {e}"));
        }
        // Only a name from the fixed list reaches `open -a`.
        Some(name) => {
            let name = BROWSERS
                .iter()
                .find(|b| **b == name)
                .ok_or("That browser is not available. Choose another one under Open.")?;
            let mut child = std::process::Command::new("open")
                .args(["-a", name, url])
                .spawn()
                .map_err(|e| format!("Could not open {name}: {e}"))?;
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return Ok(());
        }
    }
    if let Ok(mut armed) = state.0.lock() {
        armed.target = job.zip(scene).map(|(job, scene)| Target { job, scene });
    }
    let url = Url::parse(url).map_err(|e| e.to_string())?;
    let title = format!("{name} — Takeforge");
    if let Some(window) = app.get_webview_window(LABEL) {
        // Another service was chosen: the same window goes there.
        if window
            .url()
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            != url.host_str().map(str::to_owned)
        {
            window.navigate(url).map_err(|e| e.to_string())?;
            let _ = window.set_title(&title);
        }
        let _ = window.unminimize();
        return window.set_focus().map_err(|e| e.to_string());
    }
    let dir = downloads_dir(&app).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not prepare the downloads folder: {e}"))?;
    let events = app.clone();
    WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::External(url))
        .title(&title)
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
                            serde_json::json!("The download did not finish. Download it again."),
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
                            serde_json::json!("The download was saved but not added to a scene. Press Make on the scene first, then download again."),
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
        .map_err(|e| format!("Could not open {name}: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{destination, gemini_browsers, remove_from, remove_old, service, KEEP};
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    #[test]
    fn only_old_downloads_and_the_ones_a_scene_took_are_removed() {
        let root = std::env::temp_dir().join(format!("tf-downloads-{}", std::process::id()));
        let dir = root.join("gemini-downloads");
        std::fs::create_dir_all(&dir).expect("mkdir");
        let (taken, waiting, own) = (dir.join("a.mp4"), dir.join("b.mp4"), root.join("own.mp4"));
        for file in [&taken, &waiting, &own] {
            std::fs::write(file, "x").expect("write");
        }
        remove_from(&dir, &own);
        assert!(own.exists(), "the user's own file is never removed");
        remove_from(&dir, &taken);
        assert!(!taken.exists());

        remove_old(&dir, SystemTime::now());
        assert!(waiting.exists());
        remove_old(&dir, SystemTime::now() + KEEP + Duration::from_secs(60));
        assert!(!waiting.exists());
        remove_from(&root.join("missing"), &root.join("missing").join("x"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_unknown_service_falls_back_to_gemini() {
        assert_eq!(service(Some("sora")).0, "Sora (ChatGPT)");
        assert_eq!(service(Some("x")).1, "https://gemini.google.com/app");
        assert_eq!(service(None).0, "Gemini (Veo)");
    }

    #[test]
    fn takeforge_and_default_browser_are_always_offered_first() {
        let ids: Vec<String> = gemini_browsers().into_iter().map(|b| b.id).collect();
        assert_eq!(&ids[..2], ["takeforge", "default"]);
    }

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
