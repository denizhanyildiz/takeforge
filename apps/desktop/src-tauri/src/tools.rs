//! The Takeforge MCP server: the app's steps as tools for the model in the conversation
//! (TF-00016).
//!
//! Purpose: speak MCP to the CLI over a loopback socket for the length of one turn, ask the user
//! before anything changes, and run each tool through the same command the screens use.
//! Ownership: permissions granted last as long as the app runs, per conversation. Invariants:
//! every call gets a decision before it runs; approving a cast is asked every time; a tool only
//! reaches videos inside the pipeline's `output/`; the listener is closed with the turn.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use crate::permission::{Decision, PermissionPolicy};
use serde_json::{json, Map, Value};
use takeforge_core::{HeavyJobKind, HeavyJobLock};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::usage::estimate;
use crate::{commands, english, jobs, AppState};

const SERVER: &str = "takeforge";
/// The longest tool result sent back to the model, in characters.
const RESULT_LIMIT: usize = 20_000;

/// Added to the conversation's instructions when the tool can use these tools.
pub const INSTRUCTIONS: &str = "You can work in the app with the takeforge tools: they list and \
create videos, save scenarios, run the checks, approve the cast, record narration, draw and import clips, build the \
video and write its upload text. Every step can be changed at any time, also when a later one is \
done; read the step's present state first (read_scenario, video_settings, clip_status, \
upload_text), change only what the user asked for, and say which later steps must be made again. \
Use them when the user asks for something to be done; the app asks the user \
for permission itself, so do not ask again in text. Never invent the user's choices for the cast: \
propose looks and call approve_cast, which shows them to the user. If a tool is refused, say so \
and do not retry it. Before writing a scenario, read writing_rules for that video. Important: never end an answer with a list of \
things you could do, or with a question such as \"Which would you like?\". Whenever the user has \
a choice to make, call the ask_user tool with 2 to 4 short options; the app shows them as \
buttons and tells you the number of the one picked, or the answer they typed. The user can also change a video on the app's own screens \
between two of your messages (approve the cast, record, import clips), so an earlier tool result \
may be out of date: before you say what is done or still pending, call the status tools again.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Changes nothing: runs without asking.
    Read,
    /// Asked once; the answer covers the tool for the rest of the conversation.
    Write,
    /// Asked every time.
    Gate,
}

struct Tool {
    name: &'static str,
    kind: Kind,
    /// Heading of the permission card.
    title: &'static str,
    description: &'static str,
    /// Argument name, JSON type, required.
    args: &'static [(&'static str, &'static str, bool)],
}

const VIDEO: (&str, &str, bool) = ("video", "string", true);

#[rustfmt::skip]
const TOOLS: &[Tool] = &[
    Tool { name: "ask_user", kind: Kind::Read, title: "Ask you", args: &[("question", "string", true), ("options", "array", true)],
        description: "Ask the user one question with 2 to 4 short choices shown as buttons; they may also type their own answer. Returns the answer." },
    Tool { name: "list_videos", kind: Kind::Read, title: "List videos", args: &[],
        description: "Every video with its folder id, title and current step." },
    Tool { name: "check_topic", kind: Kind::Read, title: "Check a topic", args: &[("topic", "string", true)],
        description: "Whether a topic was already made or is too close to one that was." },
    Tool { name: "writing_rules", kind: Kind::Read, title: "Read the writing rules", args: &[VIDEO],
        description: "The rules and the JSON shape a scenario for this video must follow." },
    Tool { name: "read_scenario", kind: Kind::Read, title: "Read the scenario", args: &[VIDEO],
        description: "The saved scenario as it is now, with the findings about its wording. To change it, edit this object and send all of it to save_scenario." },
    Tool { name: "video_settings", kind: Kind::Read, title: "Read the settings", args: &[VIDEO],
        description: "The video's visual style and language with the ones to choose from, the narrator's voice, and the subtitles, speed and music every video gets." },
    Tool { name: "check_video", kind: Kind::Read, title: "Check a video", args: &[VIDEO],
        description: "Quality report: cast status, weak wording and realism risks." },
    Tool { name: "cast_list", kind: Kind::Read, title: "Read the cast", args: &[VIDEO],
        description: "Everything visible that the user must approve a look for." },
    Tool { name: "narration_status", kind: Kind::Read, title: "Read the narration", args: &[VIDEO],
        description: "Scenes and lengths of the recorded narration, if any." },
    Tool { name: "clip_status", kind: Kind::Read, title: "Read the clips", args: &[VIDEO],
        description: "Which clips are imported and which are missing." },
    Tool { name: "video_status", kind: Kind::Read, title: "Read the video", args: &[VIDEO],
        description: "Whether the video is built, and what is still missing." },
    Tool { name: "upload_text", kind: Kind::Read, title: "Read the upload text", args: &[VIDEO],
        description: "Title, description and hashtags for YouTube of a built video, and whether it is published." },
    Tool { name: "set_style", kind: Kind::Write, title: "Change the style or language",
        args: &[VIDEO, ("look", "string", false), ("language", "string", false)],
        description: "Give the video another visual style or language (ids from video_settings). Prompts made from now on use the style; after another language the scenario and the narration must be made again." },
    Tool { name: "set_voice", kind: Kind::Write, title: "Change the narrator's voice", args: &[("voice", "string", true)],
        description: "The voice of every narration recorded from now on: af_bella, af_heart, bf_emma (women), am_michael, am_fenrir, am_puck, bm_george (men)." },
    Tool { name: "set_sound_and_subtitles", kind: Kind::Write, title: "Change the sound and subtitles",
        args: &[("changes", "object", true)],
        description: "Change some of the values video_settings gives under sound_and_subtitles, for every video built from now on: speed 0.7-1.3 (needs a new narration), words per subtitle 1-5, size 40-110, height 300-1400, highlight true/false, fill, outline and accent as #RRGGBB, musicLevel 0-0.5, music (a file the user named, or null)." },
    Tool { name: "write_scenario", kind: Kind::Write, title: "Write the scenario", args: &[VIDEO],
        description: "Let the app's own writer and fact checker write the whole scenario from the topic, replacing the saved one. Takes minutes. For a change the user described, use read_scenario and save_scenario." },
    Tool { name: "create_video", kind: Kind::Write, title: "Create a new video", args: &[("topic", "string", true)],
        description: "Create the folder of a new how-to video. Returns its id." },
    Tool { name: "save_scenario", kind: Kind::Write, title: "Save the scenario",
        args: &[VIDEO, ("scenario", "object", true)],
        description: "Validate and save the scenario (the JSON object described by writing_rules). Resets cast approval." },
    Tool { name: "make_narration", kind: Kind::Write, title: "Record the narration", args: &[VIDEO],
        description: "Record the narration and write the clip brief. Takes minutes." },
    Tool { name: "add_clip", kind: Kind::Write, title: "Import a clip",
        args: &[VIDEO, ("file", "string", true), ("scene", "integer", true), ("shot", "integer", false)],
        description: "Import a video file the user named as the clip of a scene." },
    Tool { name: "draw_clip", kind: Kind::Write, title: "Draw a clip",
        args: &[VIDEO, ("scene", "integer", true), ("show", "string", true), ("kind", "string", false), ("change", "string", false)],
        description: "Draw an animated clip for a scene with the user's own plan. `show` says what the scene shows, `kind` is drawing (default), diagram or text, `change` says what to change in the drawing made before. Takes a minute or two. Returns the preview's file: the user sees it on the Clips step; after they agree, put it on the scene with add_clip." },
    Tool { name: "build_video", kind: Kind::Write, title: "Build the video", args: &[VIDEO],
        description: "Assemble the final video. Takes minutes." },
    Tool { name: "save_upload_text", kind: Kind::Write, title: "Change the upload text",
        args: &[VIDEO, ("title", "string", true), ("description", "string", true), ("hashtags", "string", true)],
        description: "Save the YouTube title (up to 100 characters), description and hashtags of a built video. Send all three; take what should stay from upload_text." },
    Tool { name: "make_slides", kind: Kind::Write, title: "Draw the carousel slides", args: &[VIDEO],
        description: "Draw the scenario as picture slides for a carousel post, replacing the slides made before." },
    Tool { name: "mark_published", kind: Kind::Write, title: "Mark as published",
        args: &[VIDEO, ("published", "boolean", true), ("url", "string", false)],
        description: "Note that the user published the video on YouTube, with its link if they gave one, or take the mark back. Uploads nothing." },
    Tool { name: "approve_cast", kind: Kind::Gate, title: "Approve the cast",
        args: &[VIDEO, ("answers", "object", true)],
        description: "Show the user the proposed look of every entry of cast_list (entity name to description) and approve the cast if they agree." },
];

fn catalog() -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|tool| {
            let properties: Map<String, Value> = tool
                .args
                .iter()
                .map(|(name, kind, _)| {
                    let schema = match *kind {
                        "array" => json!({ "type": kind, "items": { "type": "string" } }),
                        _ => json!({ "type": kind }),
                    };
                    ((*name).to_string(), schema)
                })
                .collect();
            let required: Vec<&str> = tool
                .args
                .iter()
                .filter(|(_, _, required)| *required)
                .map(|(name, ..)| *name)
                .collect();
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": { "type": "object", "properties": properties, "required": required },
                "annotations": { "readOnlyHint": tool.kind == Kind::Read },
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// The same tools in the OpenAI function shape, for a model the app talks to directly.
pub fn functions() -> Vec<Value> {
    catalog()["tools"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|t| {
                    json!({ "type": "function", "function": {
                        "name": t["name"],
                        "description": t["description"],
                        "parameters": t["inputSchema"],
                    } })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tools written out, for a model that may not read its CLI's own tool descriptions.
pub fn outline() -> String {
    let mut text = String::from(
        "The takeforge tools are on the MCP server `takeforge_takeforge`. Call them directly; do \
         not try to read files about them (reading files is blocked). Arguments (`?` = optional):",
    );
    for tool in TOOLS {
        let args: Vec<String> = tool
            .args
            .iter()
            .map(|(name, kind, required)| {
                let optional = if *required { "" } else { "?" };
                format!("{name}{optional}: {kind}")
            })
            .collect();
        text.push_str(&format!(
            "\n- {}({}): {}",
            tool.name,
            args.join(", "),
            tool.description
        ));
    }
    text
}

/// What the user has allowed, per conversation, and the questions waiting for an answer.
#[derive(Default)]
pub struct Permissions {
    allowed: Mutex<HashMap<String, HashSet<&'static str>>>,
    waiting: Mutex<HashMap<(String, u64), oneshot::Sender<Reply>>>,
    next: AtomicU64,
    /// Conversations whose tool is recording, building or writing right now, with that tool.
    long: Mutex<HashMap<String, String>>,
}

impl Permissions {
    fn decide(&self, conversation: &str, tool: &Tool) -> Decision {
        let mut policy = PermissionPolicy::default();
        for t in TOOLS.iter().filter(|t| t.kind == Kind::Read) {
            policy
                .tools
                .insert(format!("{SERVER}__{}", t.name), Decision::Allow);
        }
        if tool.kind == Kind::Write
            && self.allowed.lock().is_ok_and(|a| {
                a.get(conversation)
                    .is_some_and(|names| names.contains(tool.name))
            })
        {
            return Decision::Allow;
        }
        policy.decide(SERVER, tool.name)
    }

    fn wait(&self, conversation: &str) -> (u64, oneshot::Receiver<Reply>) {
        let request = self.next.fetch_add(1, Ordering::Relaxed);
        let (send, receive) = oneshot::channel();
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.insert((conversation.to_string(), request), send);
        }
        (request, receive)
    }

    /// The user's answer to question `request`; unknown or old questions are ignored.
    pub fn answer(&self, conversation: &str, request: u64, reply: Reply) {
        let sender = self
            .waiting
            .lock()
            .ok()
            .and_then(|mut w| w.remove(&(conversation.to_string(), request)));
        if let Some(sender) = sender {
            let _ = sender.send(reply);
        }
    }

    /// Whether a step that Stop should cancel is running for this conversation.
    pub fn long_step(&self, conversation: &str) -> Option<String> {
        self.long.lock().ok()?.get(conversation).cloned()
    }

    fn set_long(&self, conversation: &str, running: Option<&str>) {
        if let Ok(mut long) = self.long.lock() {
            if let Some(tool) = running {
                long.insert(conversation.to_string(), tool.to_string());
            } else {
                long.remove(conversation);
            }
        }
    }

    /// Drop the questions of a turn that ended.
    pub fn end_turn(&self, conversation: &str) {
        if let Ok(mut waiting) = self.waiting.lock() {
            waiting.retain(|(id, _), _| id != conversation);
        }
    }
}

/// What the user gave back to a waiting tool.
#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    /// Yes or no to a permission question.
    Allow(bool),
    /// The answer to the model's own question, or the file the window made.
    Text(String),
    /// The window could not do what the tool asked, with the reason.
    Failed(String),
}

/// What a turn did, kept with the answer.
#[derive(Default)]
pub struct Log {
    pub actions: Vec<String>,
    /// Job folder of a video the turn created.
    pub created: Option<String>,
    /// Estimated tokens of the tool calls and their results.
    pub tokens: u32,
}

/// Runs the calls of one protocol session.
pub trait Host: Sync {
    fn call(&self, name: &str, args: &Value)
        -> impl Future<Output = Result<String, String>> + Send;
}

/// The answer to one JSON-RPC message; `None` for notifications.
async fn respond(host: &impl Host, message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": SERVER, "version": env!("CARGO_PKG_VERSION") },
        }),
        "ping" => json!({}),
        "tools/list" => catalog(),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let (text, failed) = match host.call(name, &params["arguments"]).await {
                Ok(text) => (text, false),
                Err(text) => (text, true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": failed })
        }
        method => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("unknown method {method}") },
            }))
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// Serve every connection that knows `token`, one at a time, until this future is dropped.
pub async fn serve(listener: TcpListener, token: &str, host: &impl Host) {
    while let Ok((socket, _)) = listener.accept().await {
        let (read, mut write) = socket.into_split();
        let mut lines = BufReader::new(read).lines();
        if !matches!(lines.next_line().await, Ok(Some(line)) if line == token) {
            continue;
        }
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(reply) = respond(host, &message).await {
                if write
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .is_err()
                {
                    break;
                }
            }
        }
    }
}

fn text<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args[name]
        .as_str()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| format!("`{name}` is missing."))
}

fn number(args: &Value, name: &str) -> Option<u32> {
    args[name].as_u64().and_then(|n| u32::try_from(n).ok())
}

/// The buttons of a question: at least two, at most four.
fn choices(args: &Value) -> Result<Vec<&str>, String> {
    let options: Vec<&str> = args["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|o| !o.trim().is_empty())
        .collect();
    match options.len() {
        2..=4 => Ok(options),
        _ => Err("Give 2 to 4 options.".into()),
    }
}

/// The job folder of a video id, only if it is a folder of `<root>/output`.
fn job_of(root: &Path, id: &str) -> Result<PathBuf, String> {
    let job = root.join("output").join(id);
    let plain = !id.contains(['/', '\\']) && id != "." && id != "..";
    if plain && jobs::reveal_target(root, &job).is_some() && job.join("scenario.json").is_file() {
        Ok(job)
    } else {
        Err(format!(
            "There is no video `{id}`. Use list_videos for the ids."
        ))
    }
}

/// The lines of the permission card.
fn details(name: &str, args: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(video) = args["video"].as_str() {
        lines.push(format!("Video: {video}"));
    }
    match name {
        "create_video" => lines.extend(args["topic"].as_str().map(str::to_string)),
        "save_scenario" => {
            let scenario = &args["scenario"];
            lines.extend(scenario["title"].as_str().map(str::to_string));
            for (i, scene) in scenario["scenes"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                let said = scene["narration"].as_str().unwrap_or("(no narration)");
                lines.push(format!("{}. {said}", i + 1));
            }
        }
        "approve_cast" => {
            for (entity, look) in args["answers"].as_object().into_iter().flatten() {
                let look = look.as_str().filter(|l| !l.is_empty());
                lines.push(format!("{entity}: {}", look.unwrap_or("(keep as written)")));
            }
        }
        "add_clip" => {
            lines.extend(args["file"].as_str().map(str::to_string));
            if let Some(scene) = number(args, "scene") {
                lines.push(format!("Scene {scene}"));
            }
        }
        "set_style" | "set_voice" | "draw_clip" | "save_upload_text" | "mark_published" => {
            for (name, value) in args.as_object().into_iter().flatten() {
                if name != "video" {
                    lines.push(setting(name, value));
                }
            }
        }
        "set_sound_and_subtitles" => {
            for (name, value) in args["changes"].as_object().into_iter().flatten() {
                lines.push(setting(name, value));
            }
        }
        _ => {}
    }
    lines
}

/// `name: value`, a text without its quotes.
fn setting(name: &str, value: &Value) -> String {
    match value.as_str() {
        Some(text) => format!("{name}: {text}"),
        None => format!("{name}: {value}"),
    }
}

/// A command result as text for the model, without the bulky drawing data.
fn result_text(mut value: Value) -> String {
    if let Some(object) = value.as_object_mut() {
        object.remove("waveform");
    }
    let text = value.to_string();
    match text.char_indices().nth(RESULT_LIMIT) {
        Some((cut, _)) => format!("{}… (cut)", &text[..cut]),
        None => text,
    }
}

/// The app behind one turn of one conversation.
pub struct AppHost<'a> {
    pub app: AppHandle,
    pub permissions: &'a Permissions,
    pub conversation: String,
    /// The channel new videos are made for.
    pub channel: Option<String>,
    pub log: Mutex<Log>,
}

impl Host for AppHost<'_> {
    async fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        let tool = TOOLS
            .iter()
            .find(|t| t.name == name)
            .ok_or_else(|| format!("There is no tool `{name}`."))?;
        let root = self
            .app
            .state::<AppState>()
            .settings
            .lock()
            .await
            .shorts_root
            .clone();
        let root =
            root.ok_or("No pipeline folder is set. Choose it in Settings → Video engine.")?;
        if name == "ask_user" {
            return self.ask(args).await;
        }
        if name == "draw_clip" {
            wish(args)?;
        }
        // Refuse a wrong video before asking the user about it.
        let job = match tool.args.contains(&VIDEO) {
            true => Some(job_of(&root, text(args, "video")?)?),
            false => None,
        };
        match self.permissions.decide(&self.conversation, tool) {
            Decision::Allow => {}
            Decision::Deny => return Err("This tool is not allowed.".into()),
            Decision::Ask => {
                let (request, answer) = self.permissions.wait(&self.conversation);
                let _ = self.app.emit(
                    "chat-permission",
                    json!({
                        "id": self.conversation,
                        "request": request,
                        "title": tool.title,
                        "lines": details(name, args),
                        "everyTime": tool.kind == Kind::Gate,
                    }),
                );
                if !matches!(answer.await, Ok(Reply::Allow(true))) {
                    self.record(format!("Not allowed: {}", tool.title));
                    return Err("The user did not allow this.".into());
                }
                if tool.kind == Kind::Write {
                    if let Ok(mut allowed) = self.permissions.allowed.lock() {
                        allowed
                            .entry(self.conversation.clone())
                            .or_default()
                            .insert(tool.name);
                    }
                }
            }
        }
        // Its own task: a command finishes even if the turn is stopped while it runs, so the
        // worker's replies are never left unread.
        let app = self.app.clone();
        let channel = self.channel.clone();
        let (name_owned, args_owned) = (name.to_string(), args.clone());
        let long = matches!(
            name,
            "make_narration" | "add_clip" | "build_video" | "write_scenario"
        );
        if long {
            self.permissions.set_long(&self.conversation, Some(name));
        }
        let ran = match (name, &job) {
            // The window draws: it paints what the model wrote (`src/lib/sceneMaker.ts`).
            ("draw_clip", Some(job)) => Ok(self.draw(job, args).await),
            _ => {
                tauri::async_runtime::spawn(async move {
                    run(app, &name_owned, &args_owned, job, channel).await
                })
                .await
            }
        };
        self.permissions.set_long(&self.conversation, None);
        let ran = ran.map_err(|e| e.to_string())?;
        // Reads leave no trace, except the two that have a card to open (quality report, cast).
        let shown = matches!(name, "check_video" | "cast_list");
        if tool.kind != Kind::Read || shown {
            let outcome = if ran.is_ok() { "" } else { " (failed)" };
            self.record(format!("{}{outcome}", tool.title));
            let created = ran
                .as_ref()
                .ok()
                .filter(|_| name == "create_video")
                .and_then(|v| v["job"].as_str().map(str::to_string));
            if let (Some(path), Ok(mut log)) = (&created, self.log.lock()) {
                log.created = Some(path.clone());
            }
            if tool.kind != Kind::Read {
                let _ = self.app.emit(
                    "agent-changed",
                    json!({ "id": self.conversation, "created": created, "topic": args["topic"] }),
                );
            }
        }
        let result = ran.map(result_text);
        // The model writes the call and reads the result: both are tokens of the turn.
        if let (Ok(text), Ok(mut log)) = (&result, self.log.lock()) {
            log.tokens += estimate(&args.to_string()) + estimate(text);
        }
        result
    }
}

impl AppHost<'_> {
    /// Show the model's question with its choices and wait for the user.
    async fn ask(&self, args: &Value) -> Result<String, String> {
        let question = text(args, "question")?;
        let options = choices(args)?;
        let (request, answer) = self.permissions.wait(&self.conversation);
        let _ = self.app.emit(
            "chat-question",
            json!({
                "id": self.conversation,
                "request": request,
                "question": question,
                "options": options,
            }),
        );
        match answer.await {
            Ok(Reply::Text(reply)) => {
                self.record(format!("{question} → {reply}"));
                // The options are in the app's language; the model knows them by number.
                if let Some(at) = options.iter().position(|o| *o == reply) {
                    return Ok(format!("The user picked option {}.", at + 1));
                }
                let count = english::For {
                    run: format!("call:chat:{}", self.conversation),
                    job: None,
                };
                let english = english::to_english(&self.app, &reply, &count).await;
                Ok(english.unwrap_or(reply))
            }
            _ => Err("The user did not answer.".into()),
        }
    }

    /// Let the window draw a scene and wait for the preview's file.
    async fn draw(&self, job: &Path, args: &Value) -> Result<Value, String> {
        let wish = wish(args)?;
        let (request, answer) = self.permissions.wait(&self.conversation);
        let _ = self.app.emit(
            "chat-draw",
            json!({ "id": self.conversation, "request": request, "job": job, "wish": wish }),
        );
        match answer.await {
            Ok(Reply::Text(file)) => Ok(json!({ "file": file })),
            Ok(Reply::Failed(why)) => Err(why),
            _ => Err("The drawing was stopped.".into()),
        }
    }

    fn record(&self, action: String) {
        let _ = self.app.emit(
            "chat-action",
            json!({ "id": self.conversation, "text": action }),
        );
        if let Ok(mut log) = self.log.lock() {
            log.actions.push(action);
        }
    }
}

/// What `draw_clip` asks of the window, checked.
fn wish(args: &Value) -> Result<Value, String> {
    let kind = args["kind"].as_str().unwrap_or("drawing");
    if !matches!(kind, "drawing" | "diagram" | "text") {
        return Err("`kind` is drawing, diagram or text.".into());
    }
    Ok(json!({
        "scene": number(args, "scene").ok_or("`scene` is missing.")?,
        "show": text(args, "show")?,
        "kind": kind,
        "change": args["change"].as_str().unwrap_or_default(),
    }))
}

/// Run one allowed tool through the command the screens use.
async fn run(
    app: AppHandle,
    name: &str,
    args: &Value,
    job: Option<PathBuf>,
    channel: Option<String>,
) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let lock = app.state();
    let handle = app.clone();
    let job = || job.clone().ok_or_else(|| "`video` is missing.".to_string());
    // The commands of the long steps refuse a second one themselves; these are quick, but would
    // change a script under a step that is reading or writing it.
    let _alone = match name {
        "save_scenario" | "approve_cast" | "set_style" => {
            let lock: State<'_, HeavyJobLock> = app.state();
            if app.state::<crate::write::WriteRuns>().is_busy() {
                return Err(commands::BUSY.into());
            }
            Some(
                lock.try_acquire(HeavyJobKind::MediaAssembly)
                    .ok_or(commands::BUSY)?,
            )
        }
        _ => None,
    };
    match name {
        "list_videos" => {
            let list = commands::list_jobs(state).await?;
            serde_json::to_value(list).map_err(|e| e.to_string())
        }
        "check_topic" => commands::check_topic(state, channel, text(args, "topic")?.into()).await,
        "create_video" => {
            commands::create_job(
                handle,
                state,
                channel,
                text(args, "topic")?.into(),
                None,
                None,
            )
            .await
        }
        "writing_rules" => commands::scenario_prompt(handle, job()?).await,
        "save_scenario" => {
            let scenario = match &args["scenario"] {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            commands::save_scenario(handle, state, job()?, scenario).await
        }
        "read_scenario" => commands::saved_scenario(state, job()?).await,
        "video_settings" => {
            let looks = crate::looks::looks(app.state(), Some(job()?)).await?;
            let style = commands::video_style(handle.clone(), state).await?;
            Ok(json!({
                "style": looks,
                "voice": commands::chosen_voice(&handle),
                "sound_and_subtitles": style,
            }))
        }
        "set_style" => {
            let (look, language) = (args["look"].as_str(), args["language"].as_str());
            if look.is_none() && language.is_none() {
                return Err("Give `look`, `language` or both.".into());
            }
            if let Some(look) = look {
                crate::looks::set_look(app.state(), job()?, look.into()).await?;
            }
            if let Some(language) = language {
                let saved = crate::looks::set_language(app.state(), job()?, language.into()).await;
                saved.map_err(|e| match look {
                    Some(_) => format!("The look was saved, but not the language: {e}"),
                    None => e,
                })?;
            }
            Ok(json!({ "saved": true }))
        }
        "set_voice" => {
            crate::models::set_voice(&handle, text(args, "voice")?)?;
            Ok(json!({ "saved": true }))
        }
        "set_sound_and_subtitles" => {
            let changes = args["changes"].clone();
            if !changes.as_object().is_some_and(|c| !c.is_empty()) {
                return Err("`changes` must name at least one value.".into());
            }
            commands::save_video_style(handle, state, changes).await
        }
        "write_scenario" => {
            crate::write::write_scenario(handle, state, app.state(), job()?, false).await
        }
        "upload_text" => commands::upload_text(handle, state, job()?).await,
        "save_upload_text" => {
            let text = json!({
                "title": text(args, "title")?,
                "description": args["description"],
                "hashtags": args["hashtags"],
            });
            commands::save_upload_text(handle, state, job()?, text).await
        }
        "make_slides" => commands::carousel_make(handle, state, job()?).await,
        "mark_published" => {
            let published = args["published"]
                .as_bool()
                .ok_or("`published` is missing.")?;
            let url = args["url"].as_str().map(str::to_string);
            commands::save_published(handle, state, job()?, published, url).await
        }
        "check_video" => commands::check_job(handle, state, job()?).await,
        "cast_list" => commands::cast_entities(handle, state, job()?).await,
        "approve_cast" => {
            let answers = serde_json::from_value(args["answers"].clone())
                .map_err(|_| "`answers` must map each entity name to a description.".to_string())?;
            commands::save_told_cast(handle, state, job()?, answers).await
        }
        "narration_status" => commands::narration(handle, state, job()?).await,
        "make_narration" => commands::prepare_job(handle, state, lock, job()?).await,
        "clip_status" => commands::clips(handle, state, job()?).await,
        "add_clip" => {
            let file = PathBuf::from(text(args, "file")?);
            let scene = number(args, "scene").ok_or("`scene` is missing.")?;
            commands::add_clip(
                handle,
                state,
                lock,
                job()?,
                file,
                scene,
                number(args, "shot"),
            )
            .await
        }
        "video_status" => commands::video(handle, state, job()?).await,
        "build_video" => commands::assemble_job(handle, state, lock, job()?).await,
        _ => Err(format!("There is no tool `{name}`.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Echo;

    impl Host for Echo {
        async fn call(&self, name: &str, args: &Value) -> Result<String, String> {
            if name == "fail" {
                return Err("no".into());
            }
            Ok(format!("{name} {args}"))
        }
    }

    fn tool(name: &str) -> &'static Tool {
        TOOLS.iter().find(|t| t.name == name).expect("tool")
    }

    #[tokio::test]
    async fn the_server_lists_and_calls_tools_for_the_right_token_only() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let client = async {
            // A stranger is dropped without an answer.
            let mut stranger = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .expect("connect");
            stranger.write_all(b"guess\n").await.expect("write");
            let mut lines = BufReader::new(stranger).lines();
            assert!(!matches!(lines.next_line().await, Ok(Some(_))));

            let socket = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .expect("connect");
            let (read, mut write) = socket.into_split();
            let mut lines = BufReader::new(read).lines();
            let requests = concat!(
                "secret\n",
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"x"}}"#,
                "\n",
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                "\n",
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
                "\n",
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"fail"}}"#,
                "\n",
            );
            write.write_all(requests.as_bytes()).await.expect("write");
            let mut replies = Vec::new();
            for _ in 0..3 {
                let line = lines.next_line().await.expect("read").expect("line");
                replies.push(serde_json::from_str::<Value>(&line).expect("json"));
            }
            replies
        };
        let replies = tokio::select! {
            replies = client => replies,
            () = serve(listener, "secret", &Echo) => panic!("the server ended"),
        };
        assert_eq!(replies[0]["result"]["protocolVersion"], "x");
        assert_eq!(
            replies[1]["result"]["tools"].as_array().map(Vec::len),
            Some(TOOLS.len())
        );
        assert_eq!(replies[2]["result"]["isError"], true);
    }

    #[test]
    fn reading_is_free_writing_asks_once_and_the_cast_asks_every_time() {
        let permissions = Permissions::default();
        assert_eq!(
            permissions.decide("c", tool("list_videos")),
            Decision::Allow
        );
        assert_eq!(permissions.decide("c", tool("create_video")), Decision::Ask);
        for name in ["create_video", "approve_cast"] {
            permissions
                .allowed
                .lock()
                .expect("lock")
                .entry("c".into())
                .or_default()
                .insert(name);
        }
        assert_eq!(
            permissions.decide("c", tool("create_video")),
            Decision::Allow
        );
        assert_eq!(permissions.decide("d", tool("create_video")), Decision::Ask);
        assert_eq!(permissions.decide("c", tool("approve_cast")), Decision::Ask);
    }

    #[test]
    fn a_question_is_answered_once_and_dropped_with_its_turn() {
        let permissions = Permissions::default();
        let (request, mut answer) = permissions.wait("c");
        permissions.answer("other", request, Reply::Allow(true));
        assert!(answer.try_recv().is_err());
        permissions.answer("c", request, Reply::Text("two".into()));
        assert_eq!(answer.try_recv(), Ok(Reply::Text("two".into())));
        let (_, mut left) = permissions.wait("c");
        permissions.end_turn("c");
        assert_eq!(left.try_recv(), Err(oneshot::error::TryRecvError::Closed));
    }

    #[test]
    fn every_step_can_be_changed_and_a_change_is_asked_with_its_values() {
        for name in [
            "set_style",
            "save_scenario",
            "approve_cast",
            "set_voice",
            "make_narration",
            "draw_clip",
            "add_clip",
            "set_sound_and_subtitles",
            "build_video",
            "save_upload_text",
        ] {
            assert!(tool(name).kind != Kind::Read, "{name}");
        }
        assert_eq!(
            details(
                "set_style",
                &json!({ "video": "one", "look": "anime", "language": "tr" })
            ),
            ["Video: one", "look: anime", "language: tr"]
        );
        assert_eq!(
            details(
                "set_sound_and_subtitles",
                &json!({ "changes": { "speed": 1.1, "highlight": false } })
            ),
            ["speed: 1.1", "highlight: false"]
        );
    }

    #[test]
    fn a_drawing_needs_a_scene_and_a_known_kind() {
        let made = wish(&json!({ "scene": 2, "show": "steam rises" })).expect("valid");
        assert_eq!(
            (&made["kind"], &made["change"]),
            (&json!("drawing"), &json!(""))
        );
        assert!(wish(&json!({ "show": "steam" })).is_err());
        assert!(wish(&json!({ "scene": 1, "show": "x", "kind": "photo" })).is_err());
    }

    #[test]
    fn a_question_needs_two_to_four_choices() {
        assert_eq!(
            choices(&json!({ "options": ["a", "b"] })),
            Ok(vec!["a", "b"])
        );
        for options in [json!(["a"]), json!(["a", "b", "c", "d", "e"]), json!("a")] {
            assert!(choices(&json!({ "options": options })).is_err());
        }
    }

    #[test]
    fn only_videos_of_the_pipeline_can_be_named() {
        let root = std::env::temp_dir().join(format!("takeforge-tools-{}", std::process::id()));
        std::fs::create_dir_all(root.join("output/one")).expect("dir");
        std::fs::write(root.join("output/one/scenario.json"), "{}").expect("write");
        assert!(job_of(&root, "one").is_ok());
        for id in ["..", "one/../one", "/etc", "missing"] {
            assert!(job_of(&root, id).is_err(), "{id}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
