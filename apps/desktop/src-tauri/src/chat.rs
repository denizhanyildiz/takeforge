//! The conversation with the user's own `claude`, `codex` or `agy` (ADR-0008 route 4).
//!
//! Purpose: find, sign in to and run the CLI, one process per turn, and keep the conversations.
//! Ownership: the CLI keeps its own sign-in and session files; Takeforge keeps only the
//! transcript and session ids, under the app's data folder. Invariants: no credential file or
//! keychain item is ever opened, token variables are not passed on, a process lives only for its
//! turn and is killed with its children on Stop, and the feature is off until switched on.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;
use takeforge_providers::cli::{
    agy_plugin, is_scrubbed_env, is_session_id, CliEvent, CliTool, SignIn, UsageMeter,
};
use takeforge_providers::{local, Usage};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, Notify};

use crate::english::{self, For, Helper};
use crate::tools::{self, AppHost, Host, Permissions, Reply};
use crate::usage::{self, estimate};
use crate::{bridge, commands};

/// What every conversation begins with. `language` is the app's: messages arrive in English,
/// translated, and the answers are read in the app's language.
fn about_you(language: &str) -> String {
    format!(
        "You are the assistant inside Takeforge, a desktop app that makes short vertical videos. You \
cannot read files or open links yourself. The user's messages are translated to English for you. \
Answer in {language}, whatever language the messages are in, also the question and the options of \
ask_user. What goes to other models stays in English: looks of the cast, what a clip shows, video \
prompts. The texts of a video are in the video's own language, as its writing rules say."
    )
}

/// Why a chat command failed, in words for the screen.
#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    #[error("Switch on \"Use my own plan\" first.")]
    Off,
    #[error("{0} is not installed.")]
    NotInstalled(&'static str),
    #[error("An answer is already being written in this conversation.")]
    Busy,
    #[error("This conversation cannot be read.")]
    Unreadable,
    #[error("Could not save the conversation: {0}")]
    Save(std::io::Error),
    #[error("Could not start {0}: {1}")]
    Start(&'static str, std::io::Error),
    #[error("{0}")]
    Refused(&'static str),
    #[error("{0}")]
    Setup(String),
}

impl From<ChatError> for String {
    fn from(error: ChatError) -> String {
        error.to_string()
    }
}

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

/// One message of a transcript.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub role: Role,
    /// What the model reads: a message of the user is in English.
    pub text: String,
    /// The user's own words, when `text` is their translation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<String>,
    pub tool: CliTool,
    pub model: String,
    /// The answer failed, with the tool's own message.
    #[serde(default)]
    pub error: Option<String>,
    /// The user pressed Stop.
    #[serde(default)]
    pub stopped: bool,
    /// What the answer did in the app, in words for the screen.
    #[serde(default)]
    pub actions: Vec<String>,
}

/// The tool's own session and how much of the transcript it has seen.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Session {
    id: String,
    seen: usize,
}

/// A saved conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conversation {
    pub id: String,
    /// Job folder it belongs to; `None` before a video exists.
    pub job: Option<String>,
    pub title: String,
    pub updated: u64,
    pub messages: Vec<Message>,
    /// Extra instructions fixed when the conversation began (the writing rules of the video).
    #[serde(default)]
    context: String,
    #[serde(default)]
    sessions: BTreeMap<String, Session>,
}

/// One entry of the history menu.
#[derive(Serialize)]
pub struct Summary {
    id: String,
    title: String,
    updated: u64,
    tool: Option<CliTool>,
}

/// What the screen needs to know about one tool.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    id: CliTool,
    installed: bool,
    sign_in: SignIn,
    can_install: bool,
    models: Vec<ModelChoice>,
    /// Local model servers answering now (only for `Local`), e.g. "Ollama".
    servers: Vec<&'static str>,
}

/// One entry of the model picker.
#[derive(Serialize)]
pub struct ModelChoice {
    value: String,
    label: String,
    note: String,
}

/// Managed state. Holds no process: each turn starts its own.
pub struct ChatState {
    dir: PathBuf,
    running: Mutex<HashMap<String, Arc<Notify>>>,
    setup: Mutex<Option<Arc<Notify>>>,
    permissions: Permissions,
    /// The scene a conversation is having drawn, so that its Stop reaches the tool that draws.
    drawing: std::sync::Mutex<HashMap<String, Arc<Notify>>>,
}

impl ChatState {
    /// `dir` is a folder of the app's own data.
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            running: Mutex::default(),
            setup: Mutex::default(),
            permissions: Permissions::default(),
            drawing: std::sync::Mutex::default(),
        }
    }

    /// Run a drawing conversation `id` asked for; `None` when that conversation was stopped or its
    /// answer has ended, which drops the drawing and with it the tool's process.
    pub(crate) async fn until_stopped<T>(
        &self,
        id: &str,
        drawing: impl std::future::Future<Output = T>,
    ) -> Option<T> {
        let stop = Arc::new(Notify::new());
        if let Ok(mut all) = self.drawing.lock() {
            all.insert(id.to_owned(), stop.clone());
        }
        // Looked up after the entry is in: Stop may have come before the drawing did.
        let asked = self.running.lock().await.contains_key(id);
        let done = if asked {
            tokio::select! {
                done = drawing => Some(done),
                () = stop.notified() => None,
            }
        } else {
            None
        };
        if let Ok(mut all) = self.drawing.lock() {
            // A later drawing of this conversation may have its own entry here.
            if all.get(id).is_some_and(|now| Arc::ptr_eq(now, &stop)) {
                all.remove(id);
            }
        }
        done
    }

    /// The answer of conversation `id` is over, and so is what it was still having drawn.
    async fn ended(&self, id: &str) {
        self.running.lock().await.remove(id);
        self.stop_drawing(id);
    }

    fn stop_drawing(&self, id: &str) {
        if let Some(stop) = self
            .drawing
            .lock()
            .ok()
            .and_then(|all| all.get(id).cloned())
        {
            stop.notify_one();
        }
    }

    /// Where the tool runs: an empty folder, so there is no project for it to pick up.
    pub(crate) fn workspace(&self) -> Result<PathBuf, ChatError> {
        let path = self.dir.join("workspace");
        std::fs::create_dir_all(&path).map_err(ChatError::Save)?;
        Ok(path)
    }

    pub(crate) fn enabled(&self) -> bool {
        self.dir.join("enabled").is_file()
    }

    fn path(&self, id: &str) -> Result<PathBuf, ChatError> {
        if !is_session_id(id) {
            return Err(ChatError::Unreadable);
        }
        Ok(self.dir.join("conversations").join(format!("{id}.json")))
    }

    fn load(&self, id: &str) -> Result<Option<Conversation>, ChatError> {
        match std::fs::read(self.path(id)?) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .map_err(|_| ChatError::Unreadable),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(ChatError::Unreadable),
        }
    }

    fn save(&self, conversation: &Conversation) -> Result<(), ChatError> {
        let path = self.path(&conversation.id)?;
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(self.dir.join("conversations"))?;
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(conversation)?)?;
            std::fs::rename(&tmp, &path)
        };
        write().map_err(ChatError::Save)
    }

    /// Delete the saved conversations of a video that no longer exists. `paths` are the spellings
    /// the video may have been saved under (as given and resolved).
    pub fn forget_job(&self, paths: &[&Path]) {
        let Ok(entries) = std::fs::read_dir(self.dir.join("conversations")) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(conversation) = serde_json::from_slice::<Conversation>(&bytes) else {
                continue;
            };
            if conversation
                .job
                .as_deref()
                .is_some_and(|j| paths.iter().any(|p| Path::new(j) == *p))
            {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn list(&self, job: Option<&str>) -> Vec<Summary> {
        let Ok(entries) = std::fs::read_dir(self.dir.join("conversations")) else {
            return Vec::new();
        };
        let mut found: Vec<Summary> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| std::fs::read(e.path()).ok())
            .filter_map(|bytes| serde_json::from_slice::<Conversation>(&bytes).ok())
            .filter(|c| c.job.as_deref() == job)
            .map(|c| Summary {
                tool: c.messages.last().map(|m| m.tool),
                id: c.id,
                title: c.title,
                updated: c.updated,
            })
            .collect();
        found.sort_by_key(|c| std::cmp::Reverse(c.updated));
        found
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

/// The text sent for the newest user message: with whatever the tool's session has not seen
/// (all of it for a new session, or the turns another tool answered).
fn prompt_for(conversation: &Conversation, tool: CliTool, instructions: &str) -> String {
    let session = conversation.sessions.get(tool.program());
    let earlier = &conversation.messages[..conversation.messages.len().saturating_sub(1)];
    let seen = session.map_or(0, |s| s.seen.min(earlier.len()));
    let text = conversation.messages.last().map_or("", |m| m.text.as_str());
    let mut prompt = String::new();
    // Without a flag for instructions, they open the tool's session.
    if tool.instructions_in_prompt() && session.is_none() {
        prompt.push_str(instructions);
        prompt.push_str("\n\n");
    }
    if seen < earlier.len() {
        prompt.push_str("Earlier in this conversation:\n");
        for message in &earlier[seen..] {
            let who = match message.role {
                Role::User => "User",
                Role::Assistant => "Assistant",
            };
            prompt.push_str(&format!("{who}: {}\n", message.text));
        }
        prompt.push_str("\nNow the user says:\n");
    }
    prompt.push_str(text);
    prompt
}

// ---- processes -----------------------------------------------------------

use crate::worker::search_dirs;

pub(crate) fn find_program(tool: CliTool) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd"]
    } else {
        &[""]
    };
    search_dirs().into_iter().find_map(|dir| {
        names
            .iter()
            .map(|suffix| dir.join(format!("{}{suffix}", tool.program())))
            .find(|p| p.is_file())
    })
}

/// A child process with the environment rules applied, in its own process group.
pub(crate) fn command(program: &Path, args: &[String], cwd: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(is_scrubbed_env) {
            cmd.env_remove(&name);
        }
    }
    // A tool installed with npm needs the `node` that sits next to it.
    let path: Vec<PathBuf> = program
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .chain(search_dirs())
        .collect();
    if let Ok(joined) = std::env::join_paths(path) {
        cmd.env("PATH", joined);
    }
    #[cfg(unix)]
    {
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// A started child that is killed with its own children unless it already exited.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        if let (Ok(None), Some(pid)) = (self.0.try_wait(), self.0.id()) {
            crate::worker::kill_tree(pid);
        }
    }
}

/// Everything a pipe gives until it closes.
async fn read_all(pipe: Option<impl tokio::io::AsyncRead + Unpin>) -> String {
    let mut text = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = pipe.read_to_end(&mut text).await;
    }
    String::from_utf8_lossy(&text).into_owned()
}

/// Run `cmd` to its end; `None` if stopped or out of time. Returns success, stdout, stderr.
pub(crate) async fn run_to_end(
    mut cmd: Command,
    stop: &Notify,
    limit: Duration,
) -> std::io::Result<Option<(bool, String, String)>> {
    let mut child = Running(cmd.spawn()?);
    drop(child.0.stdin.take());
    let out = child.0.stdout.take();
    let err = child.0.stderr.take();
    let work = async { tokio::join!(child.0.wait(), read_all(out), read_all(err)) };
    tokio::select! {
        (status, out, err) = work => Ok(Some((status?.success(), out, err))),
        () = stop.notified() => Ok(None),
        () = tokio::time::sleep(limit) => Ok(None),
    }
}

/// What one turn gave.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Turn {
    pub(crate) text: String,
    pub(crate) session: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) stopped: bool,
}

/// How many times the model may call tools in one answer before it must reply.
const LOCAL_ROUNDS: usize = 12;

/// The local route as the picker sees it: the servers found on this computer and their models.
async fn local_status() -> ToolStatus {
    let servers = local::detect().await;
    let models = servers
        .iter()
        .flat_map(|server| {
            server.models.iter().map(|id| ModelChoice {
                value: id.clone(),
                label: id.clone(),
                note: server.name.to_string(),
            })
        })
        .collect();
    ToolStatus {
        id: CliTool::Local,
        installed: !servers.is_empty(),
        sign_in: if servers.is_empty() {
            SignIn::Unknown
        } else {
            SignIn::SignedIn
        },
        can_install: false,
        models,
        servers: servers.iter().map(|server| server.name).collect(),
    }
}

/// The conversation as OpenAI-shaped messages: the instructions, then every turn's text.
fn local_history(instructions: &str, messages: &[Message]) -> Vec<serde_json::Value> {
    std::iter::once(json!({ "role": "system", "content": instructions }))
        .chain(messages.iter().filter(|m| !m.text.is_empty()).map(|m| {
            let role = match m.role {
                Role::User => "user",
                Role::Assistant => "assistant",
            };
            json!({ "role": role, "content": m.text })
        }))
        .collect()
}

/// One answer from a model server on this computer, running the app's tools it asks for.
/// Every tool goes through the same permission decisions as with Claude Code.
async fn run_local(
    model: &str,
    instructions: &str,
    messages: &[Message],
    host: &AppHost<'_>,
    stop: &Notify,
    mut on_text: impl FnMut(&str),
) -> Turn {
    let mut turn = Turn::default();
    let fail = |mut turn: Turn, why: String| {
        turn.error = Some(why);
        turn
    };
    let servers = local::detect().await;
    let Some(server) = servers
        .iter()
        .find(|s| s.models.iter().any(|m| m == model))
        .or(servers.first())
    else {
        return fail(
            turn,
            "No local model server answers. Start Ollama or LM Studio and try again.".into(),
        );
    };
    let functions = tools::functions();
    let mut history = local_history(instructions, messages);
    for _ in 0..LOCAL_ROUNDS {
        let round = tokio::select! {
            () = stop.notified() => {
                turn.stopped = true;
                return turn;
            }
            round = local::round(server.port, model, &history, &functions) => round,
        };
        let round = match round {
            Ok(round) => round,
            Err(e) => return fail(turn, e.to_string()),
        };
        if !round.text.trim().is_empty() {
            let piece = if turn.text.is_empty() {
                round.text.clone()
            } else {
                format!("\n\n{}", round.text)
            };
            on_text(&piece);
            turn.text.push_str(&piece);
        }
        if round.calls.is_empty() {
            return turn;
        }
        history.push(round.message);
        for (id, name, args) in round.calls {
            let content = match host.call(&name, &args).await {
                Ok(text) | Err(text) => text,
            };
            history.push(json!({ "role": "tool", "tool_call_id": id, "content": content }));
        }
    }
    fail(
        turn,
        "The model kept calling tools without answering; try again or pick a larger model.".into(),
    )
}

/// Send `prompt` and read the answer, calling `on_text` for each new piece.
pub(crate) async fn run_turn(
    tool: CliTool,
    mut cmd: Command,
    prompt: &str,
    stop: &Notify,
    mut on_text: impl FnMut(&str),
) -> std::io::Result<Turn> {
    let mut child = Running(cmd.spawn()?);
    let stdin = child.0.stdin.take();
    let stdout = child.0.stdout.take();
    let stderr = child.0.stderr.take();
    let mut turn = Turn::default();
    let mut done = false;
    let input = async {
        if let Some(mut stdin) = stdin {
            // A tool that already gave up closes the pipe; its output says why.
            let _ = stdin.write_all(tool.stdin(prompt).as_bytes()).await;
            let _ = stdin.shutdown().await;
        }
    };
    let errors = read_all(stderr);
    let output = async {
        let Some(stdout) = stdout else { return };
        let mut lines = BufReader::new(stdout).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            for event in tool.parse_line(&line) {
                match event {
                    CliEvent::Session(id) => turn.session = Some(id),
                    CliEvent::Delta(text) => {
                        turn.text.push_str(&text);
                        on_text(&text);
                    }
                    CliEvent::Message(text) => {
                        let gap = if turn.text.is_empty() { "" } else { "\n\n" };
                        let piece = format!("{gap}{text}");
                        turn.text.push_str(&piece);
                        on_text(&piece);
                    }
                    CliEvent::Final(text) => {
                        if turn.text.is_empty() {
                            turn.text.push_str(&text);
                            on_text(&text);
                        }
                    }
                    CliEvent::Done(error) => {
                        done = true;
                        turn.error = error;
                    }
                }
            }
        }
    };
    let finished = tokio::select! {
        (_, errors, ()) = async { tokio::join!(input, errors, output) } => Some(errors),
        () = stop.notified() => None,
    };
    match finished {
        None => turn.stopped = true,
        Some(errors) => {
            let status = child.0.wait().await?;
            if turn.error.is_none() && (!done || !status.success()) && turn.text.is_empty() {
                turn.error = Some(last_line(&errors));
            }
        }
    }
    Ok(turn)
}

fn last_line(text: &str) -> String {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map_or_else(
            || "The tool stopped without an answer.".to_string(),
            |l| l.chars().take(300).collect(),
        )
}

/// An unguessable word for one turn's tool server.
fn token() -> std::io::Result<String> {
    let mut bytes = [0_u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

// ---- commands ------------------------------------------------------------

/// Whether the user switched the route on.
#[tauri::command]
pub fn chat_enabled(chat: State<'_, ChatState>) -> bool {
    chat.enabled()
}

/// Switch "Use my own plan" on or off.
#[tauri::command]
pub fn chat_set_enabled(chat: State<'_, ChatState>, enabled: bool) -> Result<(), String> {
    let flag = chat.dir.join("enabled");
    let result = if enabled {
        std::fs::create_dir_all(&chat.dir).and_then(|()| std::fs::write(&flag, b""))
    } else if flag.exists() {
        std::fs::remove_file(&flag)
    } else {
        Ok(())
    };
    Ok(result.map_err(ChatError::Save)?)
}

/// Whether the user is signed in to the tool, as the tool itself says.
pub(crate) async fn sign_in_of(tool: CliTool, program: &Path, cwd: &Path) -> SignIn {
    let args: Vec<String> = tool.status_args().iter().map(|a| a.to_string()).collect();
    let never = Notify::new();
    match run_to_end(
        command(program, &args, cwd),
        &never,
        Duration::from_secs(10),
    )
    .await
    {
        Ok(Some((ok, out, err))) => tool.parse_status(ok, &out, &err),
        _ => SignIn::Unknown,
    }
}

/// The models the tool lists for the user's account, as `(id, name)`; empty when it has no list
/// or gives none in time. Free: no model is called. Ask only a signed-in tool ([`sign_in_of`]):
/// another may wait for a sign-in.
pub(crate) async fn listed_models(
    tool: CliTool,
    program: &Path,
    cwd: &Path,
) -> Vec<(String, String)> {
    let Some(args) = tool.models_args() else {
        return Vec::new();
    };
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let never = Notify::new();
    match run_to_end(
        command(program, &args, cwd),
        &never,
        // The chat and the Models page wait for this. A list takes about 2 s; `agy` started from a
        // window sometimes never answers, and the tool works without its list.
        Duration::from_secs(6),
    )
    .await
    {
        Ok(Some((true, out, _))) => CliTool::parse_models(&out),
        _ => Vec::new(),
    }
}

/// Which tools are installed and signed in. Runs their status command; keeps nothing of it.
#[tauri::command]
pub async fn chat_tools(chat: State<'_, ChatState>) -> Result<Vec<ToolStatus>, String> {
    if !chat.enabled() {
        return Err(ChatError::Off.into());
    }
    let cwd = chat.workspace()?;
    let mut tools = Vec::new();
    for tool in CliTool::ALL {
        if tool == CliTool::Local {
            tools.push(local_status().await);
            continue;
        }
        let program = find_program(tool);
        let sign_in = match &program {
            Some(program) => sign_in_of(tool, program, &cwd).await,
            None => SignIn::Unknown,
        };
        // The account's own model list, where the tool gives one.
        let listed = match (&program, sign_in) {
            (Some(program), SignIn::SignedIn) => listed_models(tool, program, &cwd).await,
            _ => Vec::new(),
        };
        let models = tool
            .models()
            .iter()
            .map(|&(value, label, note)| ModelChoice {
                value: value.into(),
                label: label.into(),
                note: note.into(),
            })
            .chain(listed.into_iter().map(|(value, label)| ModelChoice {
                value,
                label,
                note: String::new(),
            }))
            .collect();
        tools.push(ToolStatus {
            id: tool,
            installed: program.is_some(),
            sign_in,
            can_install: tool.installer(cfg!(windows)).is_some(),
            models,
            servers: Vec::new(),
        });
    }
    Ok(tools)
}

/// How much of its allowance a signed-in tool has used, from the tool's own `/usage` readout
/// (ADR-0012). Runs the tool once, keeps only the meters (label, percent, reset time) and nothing
/// else of its output; costs no tokens. An empty list means the tool has no usage readout.
#[tauri::command]
pub async fn chat_usage(
    chat: State<'_, ChatState>,
    tool: CliTool,
) -> Result<Vec<UsageMeter>, String> {
    if !chat.enabled() {
        return Err(ChatError::Off.into());
    }
    let Some(args) = tool.usage_args() else {
        return Ok(Vec::new());
    };
    let program = find_program(tool).ok_or("That tool is not installed.")?;
    let cwd = chat.workspace()?;
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let never = Notify::new();
    match run_to_end(
        command(&program, &args, &cwd),
        &never,
        Duration::from_secs(30),
    )
    .await
    {
        Ok(Some((true, out, _))) => Ok(tool.parse_usage(&out)),
        Ok(Some((false, _, _))) => {
            Err("The tool could not show its usage. Is it signed in?".to_owned())
        }
        _ => Err("The tool did not answer in time.".to_owned()),
    }
}

async fn setup(
    chat: &ChatState,
    cmd: Command,
    what: &str,
    limit: Duration,
) -> Result<(), ChatError> {
    let stop = Arc::new(Notify::new());
    {
        let mut slot = chat.setup.lock().await;
        if slot.is_some() {
            return Err(ChatError::Refused("A setup step is already running."));
        }
        *slot = Some(stop.clone());
    }
    let result = run_to_end(cmd, &stop, limit).await;
    *chat.setup.lock().await = None;
    match result {
        Ok(Some((true, ..))) => Ok(()),
        Ok(Some((false, _, err))) => Err(ChatError::Setup(format!(
            "{what} did not finish: {}",
            last_line(&err)
        ))),
        Ok(None) => Err(ChatError::Setup(format!("{what} was stopped."))),
        Err(e) => Err(ChatError::Setup(format!("{what} could not start: {e}"))),
    }
}

/// Run the tool's own sign-in: it opens the provider's page in the browser and waits for it.
#[tauri::command]
pub async fn chat_sign_in(chat: State<'_, ChatState>, tool: CliTool) -> Result<(), String> {
    if !chat.enabled() {
        return Err(ChatError::Off.into());
    }
    let program = find_program(tool).ok_or(ChatError::NotInstalled(tool.program()))?;
    let args: Vec<String> = tool.login_args().iter().map(|a| a.to_string()).collect();
    let cmd = command(&program, &args, &chat.workspace()?);
    Ok(setup(&chat, cmd, "Sign-in", Duration::from_secs(300)).await?)
}

/// Run the provider's official installer.
#[tauri::command]
pub async fn chat_install(chat: State<'_, ChatState>, tool: CliTool) -> Result<(), String> {
    if !chat.enabled() {
        return Err(ChatError::Off.into());
    }
    let (program, args) = tool.installer(cfg!(windows)).ok_or(ChatError::Refused(
        "Install it from the provider's website.",
    ))?;
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let cmd = command(Path::new(program), &args, &chat.workspace()?);
    Ok(setup(&chat, cmd, "Installation", Duration::from_secs(600)).await?)
}

/// Stop a running sign-in or installation.
#[tauri::command]
pub async fn chat_cancel_setup(chat: State<'_, ChatState>) -> Result<(), String> {
    if let Some(stop) = chat.setup.lock().await.as_ref() {
        stop.notify_one();
    }
    Ok(())
}

/// The arguments of [`chat_send`].
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outgoing {
    /// Chosen by the screen, so it can match the events before the call returns.
    id: String,
    job: Option<String>,
    tool: CliTool,
    model: String,
    text: String,
    /// The user's own words when the window had `text` translated already (the Translate button).
    original: Option<String>,
    /// Id of the open channel, for a conversation about no video yet.
    channel: Option<String>,
    /// Writing rules of the video, taken when a conversation begins.
    context: Option<String>,
}

/// Send a message and write the answer as it arrives (`chat-event`: `{ id, text }`).
#[tauri::command]
pub async fn chat_send(
    app: AppHandle,
    chat: State<'_, ChatState>,
    mut message: Outgoing,
) -> Result<Conversation, String> {
    if !chat.enabled() {
        return Err(ChatError::Off.into());
    }
    let text = message.text.trim().to_string();
    if text.is_empty() {
        return Err(ChatError::Refused("Write a message first.").into());
    }
    // The local route has no program: a model server on this computer answers.
    let program = match message.tool {
        CliTool::Local => PathBuf::new(),
        tool => find_program(tool).ok_or(ChatError::NotInstalled(tool.program()))?,
    };
    let stop = Arc::new(Notify::new());
    {
        let mut running = chat.running.lock().await;
        if running.contains_key(&message.id) {
            return Err(ChatError::Busy.into());
        }
        running.insert(message.id.clone(), stop.clone());
    }
    let id = message.id.clone();
    let text = match in_english(&app, &message, &text, &stop).await {
        Ok(english) => {
            if english != text {
                message.original = Some(text);
                let _ = app.emit(
                    "chat-translated",
                    json!({ "id": id, "text": english, "original": message.original }),
                );
            }
            english
        }
        Err(e) => {
            chat.ended(&id).await;
            return Err(e);
        }
    };
    let result = turn(&chat, &program, message, text, &stop, Some(&app), |piece| {
        let _ = app.emit("chat-event", json!({ "id": id, "text": piece }));
    })
    .await;
    chat.permissions.end_turn(&id);
    chat.ended(&id).await;
    Ok(result?)
}

/// The message in English; asks the small model unless it is English already.
async fn in_english(
    app: &AppHandle,
    message: &Outgoing,
    text: &str,
    stop: &Notify,
) -> Result<String, String> {
    if message.original.is_some() || english::looks_english(text) {
        return Ok(text.to_owned());
    }
    let count = For {
        run: usage_run(&message.id),
        job: message.job.as_deref().map(Path::new),
    };
    let also = Helper {
        tool: message.tool,
        model: message.model.clone(),
    };
    tokio::select! {
        done = english::translate(app, text, &count, Some(also)) => done,
        () = stop.notified() => Err("Stopped before it was sent.".into()),
    }
}

/// Ledger run of a conversation, so its calls can be given to the video it leads to.
fn usage_run(id: &str) -> String {
    format!("call:chat:{id}")
}

/// The ledger's name of the route behind a tool.
fn route_name(tool: CliTool) -> String {
    match tool {
        CliTool::Local => "local".into(),
        tool => format!("cli:{}", tool.program()),
    }
}

/// Write the answer just added to `conversation` to the ledger. The model reads the instructions
/// and the whole conversation each time; `tools` are the tokens of its tool calls.
async fn count_turn(
    app: &AppHandle,
    conversation: &Conversation,
    instructions: &str,
    tools: u32,
    started: Instant,
) {
    let Some((answer, asked)) = conversation.messages.split_last() else {
        return;
    };
    if answer.error.is_some() && answer.text.is_empty() {
        return;
    }
    let asked: u32 = asked.iter().map(|m| estimate(&m.text)).sum();
    let job = conversation.job.as_deref().map(Path::new);
    let run = usage_run(&conversation.id);
    let call = usage::Call {
        run: run.clone(),
        job,
        step: "chat",
        provider: &route_name(answer.tool),
        model: &answer.model,
        started,
    };
    let used = Usage {
        input_tokens: estimate(instructions) + asked + tools,
        output_tokens: estimate(&answer.text),
        ..Usage::default()
    };
    usage::record(app, call, used).await;
    if let Some(job) = job {
        usage::claim(app, &run, job).await;
    }
}

async fn turn(
    chat: &ChatState,
    program: &Path,
    send: Outgoing,
    text: String,
    stop: &Notify,
    app: Option<&AppHandle>,
    on_text: impl FnMut(&str),
) -> Result<Conversation, ChatError> {
    let mut conversation = chat.load(&send.id)?.unwrap_or_else(|| Conversation {
        id: send.id.clone(),
        job: send.job.clone(),
        title: {
            let own = send.original.as_deref().unwrap_or(&text);
            own.lines().next().unwrap_or("").chars().take(60).collect()
        },
        updated: now(),
        messages: Vec::new(),
        context: send.context.clone().unwrap_or_default(),
        sessions: BTreeMap::new(),
    });
    let message = |role, text| Message {
        role,
        text,
        original: None,
        tool: send.tool,
        model: send.model.clone(),
        error: None,
        stopped: false,
        actions: Vec::new(),
    };
    let mut asked = message(Role::User, text);
    asked.original = send.original.clone();
    conversation.messages.push(asked);
    let started = Instant::now();
    conversation.updated = now();
    chat.save(&conversation)?;

    // The app's tools, where the CLI can take them.
    let language = app.map_or("English", english::app_language);
    let mut instructions = format!("{}\n\n{}", about_you(language), tools::INSTRUCTIONS);
    if send.tool == CliTool::Antigravity {
        instructions.push_str("\n\n");
        instructions.push_str(&tools::outline());
    }
    if let Some(video) = conversation
        .job
        .as_deref()
        .and_then(|j| Path::new(j).file_name())
    {
        instructions.push_str(&format!(
            "\n\nThe open video's id is `{}`.",
            video.to_string_lossy()
        ));
    }
    let of_job = conversation.job.as_deref().map(Path::new);
    let channel = match of_job {
        Some(job) => crate::channels::written_id(job),
        None => send.channel.clone(),
    };
    if let Some(app) = app {
        let root = commands::pipeline_root(&app.state()).await;
        if let Ok(root) = root {
            // Without its English the conversation goes on, only knowing less.
            if let Ok(brief) = crate::channels::brief(app, &root, channel.as_deref()).await {
                instructions.push_str(&format!(
                    "\n\nThe channel the videos are for:\n{}",
                    crate::channels::lines(&brief)
                ));
            }
        }
    }
    if !conversation.context.is_empty() {
        instructions.push_str("\n\nRules of the video being worked on:\n");
        instructions.push_str(&conversation.context);
    }
    let name = send.tool.program();
    if send.tool == CliTool::Local {
        let Some(app) = app else {
            return Err(ChatError::Refused("The local model needs the app window."));
        };
        let host = AppHost {
            app: app.clone(),
            permissions: &chat.permissions,
            conversation: send.id.clone(),
            channel: channel.clone(),
            log: Default::default(),
        };
        let turn = run_local(
            &send.model,
            &instructions,
            &conversation.messages,
            &host,
            stop,
            on_text,
        )
        .await;
        let mut log = host.log.into_inner().unwrap_or_default();
        if conversation.job.is_none() {
            conversation.job = log.created.take();
        }
        let mut answer = message(Role::Assistant, turn.text);
        answer.error = turn.error;
        answer.stopped = turn.stopped;
        answer.actions = log.actions;
        conversation.messages.push(answer);
        conversation.updated = now();
        chat.save(&conversation)?;
        count_turn(app, &conversation, &instructions, log.tokens, started).await;
        return Ok(conversation);
    }
    let session = conversation.sessions.get(name).map(|s| s.id.clone());
    let exe = match app {
        Some(_) => Some(std::env::current_exe().map_err(|e| ChatError::Start(name, e))?),
        None => None,
    };
    let exe = exe.as_ref().map(|p| p.to_string_lossy().into_owned());
    let args = send
        .tool
        .turn_args(
            &send.model,
            session.as_deref(),
            &instructions,
            exe.as_deref(),
        )
        .map_err(ChatError::Refused)?;
    let prompt = prompt_for(&conversation, send.tool, &instructions);
    let workspace = chat.workspace()?;
    if let (CliTool::Antigravity, Some(server)) = (send.tool, &exe) {
        for (path, content) in agy_plugin(server) {
            let path = workspace.join(path);
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder).map_err(ChatError::Save)?;
            }
            std::fs::write(path, content).map_err(ChatError::Save)?;
        }
    }
    let mut cmd = command(program, &args, &workspace);
    let mut log = tools::Log::default();
    let turn = match app {
        None => run_turn(send.tool, cmd, &prompt, stop, on_text).await,
        Some(app) => {
            // A server of this turn only, reachable with a token only its CLI is given.
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .map_err(|e| ChatError::Start(name, e))?;
            let port = listener
                .local_addr()
                .map_err(|e| ChatError::Start(name, e))?
                .port();
            let token = token().map_err(|e| ChatError::Start(name, e))?;
            cmd.env(bridge::ENV, format!("{port}:{token}"))
                // A tool waits for the user's permission and for long builds.
                .env("MCP_TOOL_TIMEOUT", "3600000")
                .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
            let host = AppHost {
                app: app.clone(),
                permissions: &chat.permissions,
                conversation: send.id.clone(),
                channel: channel.clone(),
                log: Default::default(),
            };
            let turn = tokio::select! {
                turn = run_turn(send.tool, cmd, &prompt, stop, on_text) => turn,
                () = tools::serve(listener, &token, &host) => {
                    Err(std::io::Error::other("the app's tool server stopped"))
                }
            };
            log = host.log.into_inner().unwrap_or_default();
            turn
        }
    }
    .map_err(|e| ChatError::Start(name, e))?;
    // A video made from a conversation that had none takes the conversation with it.
    if conversation.job.is_none() {
        conversation.job = log.created.take();
    }

    let failed_without_answer = turn.error.is_some() && turn.text.is_empty();
    let mut answer = message(Role::Assistant, turn.text);
    answer.error = turn.error;
    answer.stopped = turn.stopped;
    answer.actions = log.actions;
    conversation.messages.push(answer);
    conversation.updated = now();
    let lost_session = failed_without_answer
        && conversation
            .messages
            .last()
            .and_then(|m| m.error.as_deref())
            .is_some_and(|e| e.contains("No conversation found") || e.contains("session"));
    if lost_session {
        conversation.sessions.remove(name);
    } else if let Some(id) = turn.session.filter(|id| is_session_id(id)).or(session) {
        // After a failure the tool may not have kept the question: send it again next time.
        let seen = conversation.messages.len() - if failed_without_answer { 2 } else { 0 };
        conversation
            .sessions
            .insert(name.to_string(), Session { id, seen });
    }
    chat.save(&conversation)?;
    if let Some(app) = app {
        count_turn(app, &conversation, &instructions, log.tokens, started).await;
    }
    Ok(conversation)
}

/// The arguments of [`chat_polish`] and [`chat_translate`].
#[derive(Deserialize)]
pub struct Polish {
    /// The conversation and its video, for the token count.
    id: String,
    job: Option<String>,
    text: String,
}

impl Polish {
    fn count(&self) -> For<'_> {
        For {
            run: usage_run(&self.id),
            job: self.job.as_deref().map(Path::new),
        }
    }
}

/// What the small model is told for each kind of fix.
fn polish_instructions(mode: &str) -> Result<&'static str, ChatError> {
    match mode {
        "spelling" => Ok(
            "Fix the spelling, punctuation and obvious typos of the text the user \
gives you. Change nothing else: keep every word that is correct, the language, the tone and the \
line breaks. Reply with the resulting text only: no comment, no quotes.",
        ),
        "clearer" => Ok(
            "Rewrite the text the user gives you so it is clearer and more direct. \
Keep the meaning, the language, and every name, number and instruction; add nothing. Reply with \
the resulting text only: no comment, no quotes.",
        ),
        _ => Err(ChatError::Refused("Unknown fix.")),
    }
}

/// Fix a piece of the message box with the small model from Settings. Nothing is saved; the
/// screen shows the change and the user accepts or drops it.
#[tauri::command]
pub async fn chat_polish(app: AppHandle, request: Polish, mode: String) -> Result<String, String> {
    let task = polish_instructions(&mode)?;
    let count = request.count();
    english::small_model(&app, task, &request.text, "text_fix", &count, None).await
}

/// The message box in good English, before it is sent (the Translate button).
#[tauri::command]
pub async fn chat_translate(app: AppHandle, request: Polish) -> Result<String, String> {
    english::translate(&app, &request.text, &request.count(), None).await
}

/// The user's answer to a tool's permission question.
#[tauri::command]
pub fn chat_permission(chat: State<'_, ChatState>, id: String, request: u64, allow: bool) {
    chat.permissions.answer(&id, request, Reply::Allow(allow));
}

/// The user's answer to the model's own question.
#[tauri::command]
pub fn chat_answer(chat: State<'_, ChatState>, id: String, request: u64, text: String) {
    chat.permissions.answer(&id, request, Reply::Text(text));
}

/// What the window made for a tool: the file, or why it could not.
#[tauri::command]
pub fn chat_drawn(
    chat: State<'_, ChatState>,
    id: String,
    request: u64,
    file: Option<String>,
    error: String,
) {
    let reply = file.map_or(Reply::Failed(error), Reply::Text);
    chat.permissions.answer(&id, request, reply);
}

/// Stop the answer being written; what arrived stays. A long step a tool started is cancelled.
#[tauri::command]
pub async fn chat_stop(
    app: AppHandle,
    chat: State<'_, ChatState>,
    id: String,
) -> Result<(), String> {
    // Only this conversation's own step: another one may be running from a screen.
    match chat.permissions.long_step(&id).as_deref() {
        Some("write_scenario") => crate::write::write_stop(app.state()),
        Some(_) => commands::cancel_job(app.state()),
        None => {}
    }
    chat.stop_drawing(&id);
    if let Some(stop) = chat.running.lock().await.get(&id) {
        stop.notify_one();
    }
    Ok(())
}

/// Past conversations of a video (or of no video), newest first.
#[tauri::command]
pub fn chat_list(chat: State<'_, ChatState>, job: Option<String>) -> Vec<Summary> {
    chat.list(job.as_deref())
}

/// One saved conversation.
#[tauri::command]
pub fn chat_load(chat: State<'_, ChatState>, id: String) -> Result<Option<Conversation>, String> {
    Ok(chat.load(&id)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_history_is_the_instructions_then_every_turn_with_text() {
        let turn = |role, text: &str| Message {
            role,
            text: text.into(),
            original: None,
            tool: CliTool::Local,
            model: "m".into(),
            error: None,
            stopped: false,
            actions: Vec::new(),
        };
        let history = local_history(
            "rules",
            &[
                turn(Role::User, "hi"),
                turn(Role::Assistant, ""),
                turn(Role::User, "again"),
            ],
        );
        let roles: Vec<_> = history
            .iter()
            .map(|m| m["role"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(roles, ["system", "user", "user"]);
        assert_eq!(history[0]["content"], "rules");
    }

    #[test]
    fn only_known_fixes_are_done() {
        assert!(polish_instructions("spelling").is_ok());
        assert!(polish_instructions("shout").is_err());
    }

    #[test]
    fn the_app_tools_are_offered_in_the_function_shape() {
        let functions = tools::functions();
        let save = functions
            .iter()
            .find(|f| f["function"]["name"] == "save_scenario")
            .expect("save_scenario");
        assert_eq!(save["type"], "function");
        assert_eq!(save["function"]["parameters"]["required"][0], "video");
    }

    fn dir(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("takeforge-chat-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("temp dir");
        path
    }

    fn message(role: Role, tool: CliTool, text: &str) -> Message {
        Message {
            role,
            text: text.into(),
            original: None,
            tool,
            model: String::new(),
            error: None,
            stopped: false,
            actions: Vec::new(),
        }
    }

    fn conversation(messages: Vec<Message>) -> Conversation {
        Conversation {
            id: "c-1".into(),
            job: Some("/job".into()),
            title: "t".into(),
            updated: 1,
            messages,
            context: String::new(),
            sessions: BTreeMap::new(),
        }
    }

    #[test]
    fn conversations_are_saved_and_listed_per_video() {
        let chat = ChatState::new(dir("store"));
        let c = conversation(vec![message(Role::User, CliTool::Claude, "hi")]);
        chat.save(&c).expect("save");
        assert_eq!(
            chat.load("c-1").expect("load").map(|c| c.title),
            Some("t".into())
        );
        assert_eq!(chat.list(Some("/job")).len(), 1);
        assert!(chat.list(None).is_empty());
        assert!(chat.load("../x").is_err());
    }

    #[test]
    fn a_tool_that_missed_turns_is_told_about_them() {
        let mut c = conversation(vec![
            message(Role::User, CliTool::Claude, "one"),
            message(Role::Assistant, CliTool::Claude, "two"),
            message(Role::User, CliTool::Claude, "three"),
        ]);
        c.sessions.insert(
            "claude".into(),
            Session {
                id: "s".into(),
                seen: 2,
            },
        );
        assert_eq!(prompt_for(&c, CliTool::Claude, "rules"), "three");
        let codex = prompt_for(&c, CliTool::Codex, "rules");
        assert!(codex.starts_with("rules") && codex.contains("Assistant: two"));
        assert!(codex.ends_with("three"));
    }

    #[cfg(unix)]
    fn fake(dir: &Path, body: &str) -> Command {
        let script = dir.join("claude.sh");
        std::fs::write(&script, body).expect("script");
        command(Path::new("/bin/sh"), &[script.display().to_string()], dir)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_turn_streams_the_answer_without_token_variables() {
        std::env::set_var("ANTHROPIC_API_KEY", "must-not-reach-the-tool");
        let dir = dir("turn");
        let cmd = fake(
            &dir,
            r#"read line
printf '%s\n' '{"type":"system","subtype":"init","session_id":"s-9"}'
printf '{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"%s|%s"}}}\n' "$line" "${ANTHROPIC_API_KEY:-unset}"
printf '%s\n' '{"type":"result","is_error":false}'
"#,
        );
        let mut seen = String::new();
        let turn = run_turn(CliTool::Claude, cmd, "hello\n", &Notify::new(), |t| {
            seen.push_str(t)
        })
        .await
        .expect("turn");
        assert_eq!(turn.text, "hello|unset");
        assert_eq!(seen, turn.text);
        assert_eq!(turn.session.as_deref(), Some("s-9"));
        assert_eq!(turn.error, None);
    }

    #[tokio::test]
    async fn stop_reaches_the_drawing_of_its_own_conversation_only() {
        let chat = ChatState::new(PathBuf::new());
        for id in ["a", "b"] {
            let mut running = chat.running.lock().await;
            running.insert(id.into(), Arc::new(Notify::new()));
        }
        let stopped = tokio::join!(
            chat.until_stopped("a", std::future::pending::<()>()),
            chat.until_stopped("b", async {
                chat.stop_drawing("a");
                chat.stop_drawing("none");
                tokio::task::yield_now().await;
                "drawn"
            }),
        );
        assert_eq!(stopped, (None, Some("drawn")));
        // Stop came first: the drawing does not start.
        chat.ended("a").await;
        assert_eq!(chat.until_stopped("a", async { "drawn" }).await, None);
        assert!(chat.drawing.lock().is_ok_and(|all| all.is_empty()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stop_ends_the_process_and_keeps_what_arrived() {
        let dir = dir("stop");
        let cmd = fake(
            &dir,
            r#"printf '%s\n' '{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"half"}}}'
sleep 30
"#,
        );
        let stop = Notify::new();
        let started = std::time::Instant::now();
        let turn = run_turn(CliTool::Claude, cmd, "x", &stop, |_| stop.notify_one())
            .await
            .expect("turn");
        assert!(turn.stopped && turn.text == "half");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_tool_that_fails_silently_gives_its_last_error_line() {
        let dir = dir("fail");
        let cmd = fake(&dir, "echo 'not signed in' >&2\nexit 1\n");
        let turn = run_turn(CliTool::Claude, cmd, "x", &Notify::new(), |_| {})
            .await
            .expect("turn");
        assert_eq!(turn.error.as_deref(), Some("not signed in"));
    }

    /// Guardrail (ADR-0008): the route never names a place where a CLI keeps its sign-in.
    #[test]
    fn no_credential_store_is_referenced() {
        let sources = [
            include_str!("chat.rs"),
            include_str!("../../../../crates/providers/src/cli.rs"),
        ];
        for needle in [
            concat!(".credential", "s"),
            concat!("auth", ".json"),
            concat!("find-generic", "-password"),
            concat!("Claude Code-", "credentials"),
        ] {
            assert!(sources.iter().all(|s| !s.contains(needle)), "{needle}");
        }
    }
}
