//! A scene drawn by the user's own CLI (TF-00094, TF-00187): the signed-in claude, codex or agy
//! writes one animated SVG for a scene, the window paints it frame by frame
//! (`src/lib/drawScene.ts`), and the worker turns the frames into a 9:16 clip to preview.
//!
//! **Owns:** the request to the CLI (the pack's `rules/claude_scene.md`, what the script says
//! about the scene, the user's wishes) and handing the painted frames to the worker.
//! **Never:** runs what the model wrote; keeps the clip on the scene by itself (the user keeps
//! it, through the normal import).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Instant;

use serde::Deserialize;
use serde_json::{json, Value};
use takeforge_providers::{ChatRequest, Message, Role, SystemBlock};
use tauri::{ipc, AppHandle, State};

use crate::chat::ChatState;
use crate::{commands, english, jobs, models, usage, write, AppState};

/// The longest text the user can send in one field.
pub(crate) const TEXT_MAX: usize = 1500;
/// The longest earlier drawing sent back; a longer one is left out.
pub(crate) const DRAWING_MAX: usize = 60_000;

/// The window draws or paints scenes now (`src/lib/sceneMaker.ts` says so).
static WORKING: AtomicBool = AtomicBool::new(false);

/// Whether scenes are being drawn: quitting asks first and an update waits.
pub fn is_busy() -> bool {
    WORKING.load(Ordering::SeqCst)
}

/// The window began (or ended) drawing scenes. It knows best: it paints between the CLI's answer
/// and the encoding, and goes from scene to scene.
#[tauri::command]
pub fn claude_scene_working(on: bool) {
    WORKING.store(on, Ordering::SeqCst);
}

/// What the screen asks for.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wish {
    job: PathBuf,
    scene: u32,
    scenes: u32,
    seconds: f64,
    narration: String,
    show: String,
    /// `drawing`, `diagram` or `text`.
    kind: String,
    cli: String,
    model: String,
    /// The drawing the user wants to be different.
    previous: Option<String>,
    /// What should change in it, in the user's words; empty = another idea.
    #[serde(default)]
    change: String,
}

/// The user's request as the message the model reads. `scenario` and `look` are the video's own
/// files; both may be empty.
fn request_text(wish: &Wish, scenario: &Value, look: &str) -> Result<String, String> {
    let show = wish.show.trim();
    if show.is_empty() || show.chars().count() > TEXT_MAX {
        return Err(format!(
            "Say what the scene should show, in up to {TEXT_MAX} characters."
        ));
    }
    if !matches!(wish.kind.as_str(), "drawing" | "diagram" | "text") {
        return Err("Choose a kind: drawing, diagram or moving text.".into());
    }
    let mut out = format!("Kind: {}\n", wish.kind);
    if let Some(title) = scenario["title"].as_str().filter(|t| !t.trim().is_empty()) {
        out += &format!("Video: {}\n", title.trim());
    }
    out += &format!(
        "Scene {} of {}, {:.1} seconds long\n",
        wish.scene, wish.scenes, wish.seconds
    );
    if !wish.narration.trim().is_empty() {
        out += &format!("Spoken line: {}\n", wish.narration.trim());
    }
    out += &format!("What the scene should show: {show}\n");
    let same: Vec<String> = scenario["visual_bible"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some(format!("{k}: {}", v.as_str()?.trim())))
        .collect();
    if !same.is_empty() {
        out += &format!(
            "Looks that stay the same in every scene: {}\n",
            same.join("; ")
        );
    }
    if !look.is_empty() {
        out += &format!("Visual style of the video, as far as a drawing can follow it: {look}\n");
    }
    let change: String = wish.change.trim().chars().take(TEXT_MAX).collect();
    if let Some(old) = wish.previous.as_deref().filter(|p| p.len() <= DRAWING_MAX) {
        out += &if change.is_empty() {
            format!("\nYou drew the scene like this before. The user wants another one: use a clearly different picture and movement for the same action.\n{old}\n")
        } else {
            format!("\nThis is your drawing so far. Keep it and change this: {change}\n{old}\n")
        };
    } else if !change.is_empty() {
        out += &format!("The user also asks: {change}\n");
    }
    Ok(out)
}

/// The route of a CLI the user picked.
pub(crate) fn route_of(cli: &str) -> Result<&'static str, String> {
    match cli {
        "claude" => Ok("cli:claude"),
        "codex" => Ok("cli:codex"),
        "agy" => Ok("cli:agy"),
        _ => Err("Choose Claude, Codex or Antigravity to make the scene.".into()),
    }
}

/// The style sentence picked for this video; empty = the channel's own.
fn look_of(job: &Path) -> String {
    std::fs::read_to_string(job.join("look.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| Some(v["look"].as_str()?.trim().to_owned()))
        .unwrap_or_default()
}

/// Ask the user's CLI to draw the scene; returns its reply for the window to check and paint.
/// `chat` is the conversation that asked for it, whose Stop ends it.
#[tauri::command]
pub async fn claude_scene_draw(
    app: AppHandle,
    state: State<'_, AppState>,
    talks: State<'_, ChatState>,
    wish: Wish,
    chat: Option<String>,
) -> Result<String, String> {
    let drawing = draw(app, state, wish);
    match chat {
        Some(id) => talks
            .until_stopped(&id, drawing)
            .await
            .unwrap_or_else(|| Err("The drawing was stopped.".into())),
        None => drawing.await,
    }
}

async fn draw(
    app: AppHandle,
    state: State<'_, AppState>,
    mut wish: Wish,
) -> Result<String, String> {
    let route = route_of(&wish.cli)?;
    let job = jobs::job_dir(&commands::pipeline_root(&state).await?, &wish.job)?;
    let count = english::For::job(&job);
    wish.show = english::to_english(&app, &wish.show, &count).await?;
    wish.change = english::to_english(&app, &wish.change, &count).await?;
    let scenario = jobs::read_scenario_file(&job).unwrap_or_default();
    let user = request_text(&wish, &scenario, &look_of(&job))?;
    ask(&app, &job, route, wish.model, "rules/claude_scene.md", user).await
}

/// Ask a CLI for one drawing by the pack's `rules` and count its tokens for the video or picture
/// in `job`.
pub(crate) async fn ask(
    app: &AppHandle,
    job: &Path,
    route: &'static str,
    model: String,
    rules: &str,
    user: String,
) -> Result<String, String> {
    let rules = std::fs::read_to_string(models::pack_dir().join(rules))
        .map_err(|e| format!("The pack could not be read ({rules}): {e}"))?;
    let provider = write::cli_provider(app, route)?;
    let call = usage::Call {
        run: format!("call:{}", usage::job_name(job)),
        job: Some(job),
        step: "drawing",
        provider: route,
        model: &model.clone(),
        started: Instant::now(),
    };
    let reply = provider
        .complete(ChatRequest {
            // Checked against the tool's own list when its arguments are built (`turn_args`).
            model,
            system: vec![SystemBlock {
                text: rules,
                cacheable: true,
            }],
            messages: vec![Message {
                role: Role::User,
                content: user,
            }],
            tools: vec![],
            response_schema: None,
            max_output_tokens: 32_000,
        })
        .await
        .map_err(|e| e.to_string())?;
    usage::record(app, call, reply.usage).await;
    Ok(reply.text)
}

/// A header of a request that carries painted frames; empty when it is not there.
pub(crate) fn header<'a>(request: &'a ipc::Request<'_>, name: &str) -> &'a str {
    let value = request.headers().get(name).and_then(|v| v.to_str().ok());
    value.unwrap_or_default()
}

/// The folder such a request is for. A header holds ASCII only: the path is percent-encoded, read
/// back as a query value.
pub(crate) fn job_of(request: &ipc::Request<'_>) -> String {
    tauri::Url::parse(&format!("job:/?path={}", header(request, "job")))
        .ok()
        .and_then(|u| u.query_pairs().next().map(|(_, v)| v.into_owned()))
        .unwrap_or_default()
}

/// A new place for painted frames on their way to the worker. Numbered, so two encodings at the
/// same time never share a file.
pub(crate) fn frames_file() -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!(
        "takeforge-scene-{}-{}.mjpeg",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Turn the painted frames (JPEGs one after another, the request's body) into the scene's
/// preview clip. The job (percent-encoded), scene and frame rate travel as headers.
#[tauri::command]
pub async fn claude_scene_clip(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ipc::Request<'_>,
) -> Result<Value, String> {
    let ipc::InvokeBody::Raw(frames) = request.body() else {
        return Err("The painted frames did not arrive. Try again.".into());
    };
    let job = job_of(&request);
    let scene: u32 = header(&request, "scene").parse().unwrap_or(0);
    let fps: u32 = header(&request, "fps").parse().unwrap_or(0);
    let file = frames_file();
    let made = async {
        tokio::fs::write(&file, frames)
            .await
            .map_err(|e| format!("The painted frames could not be saved: {e}"))?;
        commands::call_worker(
            &app,
            &state,
            "shorts.claude_scene",
            json!({ "job": job, "scene": scene, "frames": file, "fps": fps }),
        )
        .await
    }
    .await;
    let _ = tokio::fs::remove_file(&file).await;
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish() -> Wish {
        serde_json::from_value(json!({
            "job": "/j", "scene": 1, "scenes": 7, "seconds": 5.0, "narration": "A drop falls.",
            "show": " A glowing drop falls. ", "kind": "drawing", "cli": "claude", "model": "sonnet",
        }))
        .expect("valid")
    }

    #[test]
    fn each_cli_has_its_route_and_others_are_refused() {
        assert_eq!(route_of("claude"), Ok("cli:claude"));
        assert_eq!(route_of("codex"), Ok("cli:codex"));
        assert_eq!(route_of("agy"), Ok("cli:agy"));
        assert!(route_of("bash").is_err());
    }

    #[test]
    fn the_request_says_what_the_script_knows_about_the_scene() {
        let scenario = json!({ "title": "How to make a bottle", "visual_bible": { "setting": "a glass factory", "hands": null } });
        let text = request_text(&wish(), &scenario, "anime look").expect("valid");
        assert_eq!(
            text,
            "Kind: drawing\nVideo: How to make a bottle\nScene 1 of 7, 5.0 seconds long\nSpoken line: A drop falls.\n\
             What the scene should show: A glowing drop falls.\nLooks that stay the same in every scene: setting: a glass factory\n\
             Visual style of the video, as far as a drawing can follow it: anime look\n"
        );
    }

    #[test]
    fn trying_again_sends_the_old_drawing_and_what_should_change() {
        let mut w = wish();
        w.previous = Some("<svg>old</svg>".into());
        let other = request_text(&w, &Value::Null, "").expect("valid");
        assert!(other.contains("clearly different") && other.contains("<svg>old</svg>"));
        w.change = "bigger drop".into();
        let same = request_text(&w, &Value::Null, "").expect("valid");
        assert!(same.contains("Keep it and change this: bigger drop\n<svg>old</svg>"));
        w.previous = Some("x".repeat(DRAWING_MAX + 1));
        let long = request_text(&w, &Value::Null, "").expect("valid");
        assert!(long.contains("The user also asks: bigger drop") && !long.contains("xxx"));
    }

    #[test]
    fn empty_too_long_and_unknown_wishes_are_refused() {
        for (show, kind) in [
            ("  ".to_owned(), "drawing"),
            ("x".repeat(TEXT_MAX + 1), "drawing"),
            ("x".to_owned(), "icons"),
        ] {
            let w = Wish {
                show,
                kind: kind.into(),
                ..wish()
            };
            assert!(request_text(&w, &Value::Null, "").is_err());
        }
    }
}
