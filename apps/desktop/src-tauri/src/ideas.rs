//! Topic ideas for the New video screen (TF-00157): the model the user chose as the writer
//! suggests how-to topics for their channel.
//!
//! **Owns:** the request (the pack's `rules/ideas.md` and schema, what the channel is about, the
//! videos it already has) and leaving out ideas too close to one of those.
//! **Never:** creates a video; the user picks an idea, and the normal topic check still runs.

use std::path::Path;
use std::time::Instant;

use serde_json::{json, Value};
use takeforge_packs::{lint::Lint, topics, Pack};
use takeforge_providers::{ChatRequest, Message, Role, SystemBlock};
use tauri::{AppHandle, State};

use crate::{english, jobs, models, usage, write, AppState};

/// The longest "what is your channel about" the user can send.
const ABOUT_MAX: usize = 300;
/// Longest topic the New video box takes.
const TOPIC_MAX: usize = 200;
/// How many known videos are listed to the model, newest first.
const KNOWN_MAX: usize = 100;

/// The channel's videos, made or in progress, newest first, in the topic log's shape.
fn known_videos(root: &Path) -> Vec<Value> {
    let mut known: Vec<Value> = jobs::list_jobs(root)
        .unwrap_or_default()
        .into_iter()
        .map(|j| json!({ "title": j.title }))
        .collect();
    let log = std::fs::read_to_string(root.join(jobs::TOPIC_LOG)).unwrap_or_default();
    known.extend(topics::parse(&log).into_iter().rev());
    known
}

/// The user's request as the message the model reads.
fn request_text(about: &str, known: &[Value], language: &str) -> Result<String, String> {
    let about = about.trim();
    if about.is_empty() || about.chars().count() > ABOUT_MAX {
        return Err(format!(
            "Say what your channel is about, in up to {ABOUT_MAX} characters."
        ));
    }
    let list = topics::summary(&known[..known.len().min(KNOWN_MAX)]);
    Ok(format!(
        "The channel is about: {about}\nWrite the ideas in: {language}\n\nVideos it already has:\n{}",
        if list.is_empty() { "(none)" } else { &list }
    ))
}

/// The usable ideas of a reply: hype words removed like in a scenario, with a topic, and close to no known video and no earlier idea.
fn usable(lint: &Lint, reply: &Value, mut known: Vec<Value>) -> Vec<Value> {
    let mut out = Vec::new();
    for idea in reply["ideas"].as_array().into_iter().flatten() {
        let topic = lint.clean(idea["topic"].as_str().unwrap_or_default());
        let topic = topic.as_str();
        if topic.is_empty() || topic.chars().count() > TOPIC_MAX || jobs::is_known(topic, &known) {
            continue;
        }
        known.push(json!({ "topic": topic }));
        let why = lint.clean(idea["why"].as_str().unwrap_or_default());
        out.push(json!({ "topic": topic, "why": why }));
    }
    out
}

/// Ask the writer's model for topics; `shown` are ideas the user has already seen. Returns `[{topic, why}]`, never empty.
#[tauri::command]
pub async fn topic_ideas(
    app: AppHandle,
    state: State<'_, AppState>,
    about: String,
    shown: Vec<String>,
) -> Result<Vec<Value>, String> {
    let root = crate::commands::pipeline_root(&state).await?;
    let videos = tauri::async_runtime::spawn_blocking(move || known_videos(&root))
        .await
        .map_err(|e| e.to_string())?;
    let known: Vec<Value> = shown
        .into_iter()
        .take(KNOWN_MAX / 2)
        .map(|t| json!({ "topic": t }))
        .chain(videos)
        .collect();
    let count = english::For {
        run: usage::IDEAS_RUN.into(),
        job: None,
    };
    request_text(&about, &known, "")?; // refuses a wrong text before it is translated
    let about = english::to_english(&app, &about, &count).await?;
    let user = request_text(&about, &known, english::app_language(&app))?;
    let project = models::load_project(&models::project_path(&app)?)?;
    let route = project
        .route(takeforge_core::Role::Drafter)
        .filter(|r| r.provider != "manual")
        .ok_or("Choose a writer that answers by itself in Settings → Models to get ideas.")?;
    let dir = models::pack_dir();
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name))
            .map_err(|e| format!("The pack could not be read ({name}): {e}"))
    };
    let rules = read("rules/ideas.md")?;
    let schema: Value = serde_json::from_str(&read("ideas.schema.json")?)
        .map_err(|e| format!("The pack's ideas schema is damaged: {e}"))?;
    let provider = write::provider_for(&app, &route.provider, "writer").await?;
    let call = usage::Call {
        run: usage::IDEAS_RUN.into(),
        job: None,
        step: "ideas",
        provider: &route.provider,
        model: &route.model,
        started: Instant::now(),
    };
    let reply = provider
        .complete(ChatRequest {
            model: route.model.clone(),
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
    usage::record(&app, call, reply.usage).await;
    let reply = takeforge_packs::scenario::extract_json(&reply.text)
        .ok()
        .filter(|r| r["ideas"].as_array().is_some_and(|a| !a.is_empty()))
        .ok_or("The reply was not a list of ideas. Try again.")?;
    let pack = tauri::async_runtime::spawn_blocking(|| Pack::load(&models::pack_dir()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("The pack could not be loaded: {e}"))?;
    let ideas = usable(&pack.lint, &reply, known);
    if ideas.is_empty() {
        return Err("Every idea was too close to a video you already have. Try again, or say more about your channel.".into());
    }
    Ok(ideas)
}

#[cfg(test)]
mod tests {
    use super::{models, request_text, usable, Pack};
    use serde_json::json;

    #[test]
    fn the_request_lists_the_known_videos_and_needs_a_channel() {
        let known = [json!({ "title": "How to Froth Milk" })];
        let text = request_text(" coffee at home ", &known, "Turkish").expect("valid");
        assert!(
            text.starts_with("The channel is about: coffee at home\nWrite the ideas in: Turkish\n")
        );
        assert!(text.ends_with("- How to Froth Milk"));
        assert!(request_text("coffee", &[], "English")
            .expect("valid")
            .ends_with("(none)"));
        assert!(request_text("  ", &known, "English").is_err());
        assert!(request_text(&"x".repeat(301), &known, "English").is_err());
    }

    #[test]
    fn known_repeated_and_damaged_ideas_are_left_out() {
        let pack = Pack::load(&models::pack_dir()).expect("the repository's pack");
        let reply = json!({ "ideas": [
            { "topic": "How to Boil Perfect Soft-Boiled Eggs", "why": "Timing is hard." },
            { "topic": "How to froth milk", "why": "made before" },
            { "topic": " How to descale a kettle ", "why": "Limescale slows it down." },
            { "topic": "how to descale a kettle", "why": "again" },
            { "topic": "", "why": "empty" },
            { "why": "no topic" },
            "text",
        ]});
        assert_eq!(
            usable(
                &pack.lint,
                &reply,
                vec![json!({ "title": "How to Froth Milk" })]
            ),
            vec![
                json!({ "topic": "How to Boil great Soft-Boiled Eggs", "why": "Timing is hard." }),
                json!({ "topic": "How to descale a kettle", "why": "Limescale slows it down." })
            ]
        );
        assert!(usable(&pack.lint, &json!([]), vec![]).is_empty());
    }
}
