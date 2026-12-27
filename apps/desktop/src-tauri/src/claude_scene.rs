//! A scene made by the user's own CLI (TF-00094; any of claude, codex or agy since TF-00109): the
//! signed-in CLI writes an animation recipe for one scene, and the worker draws it into a 9:16 clip
//! for the user to preview.
//!
//! **Owns:** the request to Claude (the pack's `rules/claude_scene.md` and schema, the user's
//! "what should it show" and style) and handing the recipe to the worker.
//! **Never:** runs what Claude wrote: the reply is JSON data the worker checks before drawing;
//! keeps the clip on the scene by itself (the user keeps it, through the normal import).

use std::path::PathBuf;

use serde_json::{json, Value};
use takeforge_providers::{ChatRequest, Message, Role, SystemBlock};
use tauri::{AppHandle, State};

use crate::{commands, models, write, AppState};

/// The longest "what should it show" the user can send.
const SHOW_MAX: usize = 600;

/// The user's request as the message Claude reads.
fn request_text(show: &str, style: &str) -> Result<String, String> {
    let show = show.trim();
    if show.is_empty() || show.chars().count() > SHOW_MAX {
        return Err(format!(
            "Say what the scene should show, in up to {SHOW_MAX} characters."
        ));
    }
    if !matches!(style, "text" | "diagram") {
        return Err("Choose a style: moving text or a simple diagram.".into());
    }
    Ok(format!(
        "Style: {style}\nWhat the scene should show: {show}"
    ))
}

/// The route and usual model for a CLI the user picked: Sonnet on Claude (enough for a small recipe, light
/// on the plan), each other tool's own default model.
fn route_of(cli: &str) -> Result<(&'static str, &'static str), String> {
    match cli {
        "claude" => Ok(("cli:claude", "sonnet")),
        "codex" => Ok(("cli:codex", "")),
        "agy" => Ok(("cli:agy", "")),
        _ => Err("Choose Claude, Codex or Antigravity to make the scene.".into()),
    }
}

/// Ask the user's CLI for the scene's animation and draw it; returns the preview clip.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // the names are the screen's IPC fields
pub async fn claude_scene_make(
    app: AppHandle,
    state: State<'_, AppState>,
    job: PathBuf,
    scene: u32,
    show: String,
    style: String,
    cli: Option<String>,
    model: Option<String>,
) -> Result<Value, String> {
    let (route, usual) = route_of(cli.as_deref().unwrap_or("claude"))?;
    // Checked against the tool's own list when its arguments are built (`turn_args`).
    let model = model.unwrap_or_else(|| usual.to_owned());
    let user = request_text(&show, &style)?;
    let dir = models::pack_dir();
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name))
            .map_err(|e| format!("The pack could not be read ({name}): {e}"))
    };
    let rules = read("rules/claude_scene.md")?;
    let schema: Value = serde_json::from_str(&read("claude_scene.schema.json")?)
        .map_err(|e| format!("The pack's scene schema is damaged: {e}"))?;
    let provider = write::cli_provider(&app, route)?;
    // shortcut: not metered in the token ledger (one small call per click); add it when the
    // usage card should count scene requests too.
    let reply = provider
        .complete(ChatRequest {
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
            response_schema: Some(schema),
            max_output_tokens: 1500,
        })
        .await
        .map_err(|e| e.to_string())?;
    let spec = takeforge_packs::scenario::extract_json(&reply.text)
        .map_err(|_| "The reply was not an animation recipe. Try again.".to_owned())?;
    commands::call_worker(
        &app,
        &state,
        "shorts.claude_scene",
        json!({ "job": job, "scene": scene, "spec": spec }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::{request_text, route_of};

    #[test]
    fn each_cli_has_its_route_and_others_are_refused() {
        assert_eq!(route_of("claude"), Ok(("cli:claude", "sonnet")));
        assert_eq!(route_of("codex"), Ok(("cli:codex", "")));
        assert_eq!(route_of("agy"), Ok(("cli:agy", "")));
        assert!(route_of("bash").is_err());
    }

    #[test]
    fn the_request_names_the_style_and_refuses_empty_or_unknown() {
        assert_eq!(
            request_text(" Spread it thin ", "text").expect("valid"),
            "Style: text\nWhat the scene should show: Spread it thin"
        );
        assert!(request_text("  ", "text").is_err());
        assert!(request_text("x", "icons").is_err());
        assert!(request_text(&"x".repeat(601), "diagram").is_err());
    }
}
