//! The personal CLI route (ADR-0008 route 4): how the user's own, unmodified `claude`, `codex` or
//! `agy` (Antigravity, for Gemini) is started and how its JSON output is read.
//!
//! Purpose: the pure half of the route (arguments, event parsing, environment rules); the desktop
//! shell owns the child processes. Invariants: nothing here opens a CLI's files or keychain
//! items, sign-in status is reduced to a three-way answer, and token variables are never passed
//! on (see [`is_scrubbed_env`]). Compiled only with the `personal-cli` feature.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A supported command-line tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CliTool {
    /// Claude Code.
    Claude,
    /// OpenAI Codex.
    Codex,
    /// Google's Antigravity CLI (Gemini).
    Antigravity,
    /// A model server on this computer (Ollama, LM Studio): no program, see `local`.
    Local,
}

/// `Current week (all models): 71% used · day 6 of 7 · resets Dec 21 at 4pm (Europe/Istanbul)`
fn parse_claude_meter(line: &str) -> Option<UsageMeter> {
    let rest = line.trim().strip_prefix("Current ")?;
    let (label, tail) = rest.split_once(": ")?;
    let (percent, tail) = tail.split_once("% used")?;
    let percent_used = percent
        .trim()
        .parse::<f32>()
        .ok()?
        .round()
        .clamp(0.0, 100.0) as u8;
    let resets = tail
        .split_once("resets ")
        .map(|(_, r)| r.trim().to_owned())
        .filter(|r| !r.is_empty());
    let mut label = label.trim().to_owned();
    if let Some(first) = label.get(..1) {
        label = first.to_uppercase() + &label[1..];
    }
    Some(UsageMeter {
        label,
        percent_used,
        resets,
    })
}

/// `Gemini Models<TAB>Weekly Limit Remaining<TAB>88%<TAB>2026-12-23T15:12:53Z`
fn parse_agy_meter(line: &str) -> Option<UsageMeter> {
    let cols: Vec<&str> = line.split('\t').map(str::trim).collect();
    if cols.len() < 3 {
        return None;
    }
    let value = cols[2].strip_suffix('%')?.trim().parse::<f32>().ok()?;
    let remaining = cols[1].to_ascii_lowercase().contains("remaining");
    let used = if remaining { 100.0 - value } else { value };
    let what = cols[1]
        .trim_end_matches("Remaining")
        .trim_end_matches("remaining")
        .trim();
    Some(UsageMeter {
        label: format!("{} · {}", cols[0], what),
        percent_used: used.round().clamp(0.0, 100.0) as u8,
        resets: cols
            .get(3)
            .filter(|r| !r.is_empty())
            .map(|r| (*r).to_owned()),
    })
}

/// Whether a tool says it is signed in. Its output is never kept or shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SignIn {
    /// The tool reports a sign-in.
    SignedIn,
    /// The tool reports none.
    SignedOut,
    /// An old version or an error; not treated as signed out.
    Unknown,
}

/// One usage meter of a tool's own `/usage` readout. Only these three fields are ever kept: the
/// rest of the output (per-project breakdowns, tips, account text) is dropped where it is parsed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMeter {
    /// What the meter measures, e.g. `Session` or `Week (all models)`.
    pub label: String,
    /// Share of the allowance already used, 0–100.
    pub percent_used: u8,
    /// When it resets, as the tool wrote it (a date text or an ISO time).
    pub resets: Option<String>,
}

/// One thing read from a line of the tool's JSON stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliEvent {
    /// Id to resume this conversation with.
    Session(String),
    /// The next piece of the answer.
    Delta(String),
    /// A whole message of the answer (tools that do not stream pieces).
    Message(String),
    /// The whole answer repeated at the end; used only if no pieces arrived.
    Final(String),
    /// The turn ended, with the tool's error message if it failed.
    Done(Option<String>),
}

impl CliTool {
    /// All tools, in the order the UI lists them.
    pub const ALL: [CliTool; 4] = [
        CliTool::Claude,
        CliTool::Codex,
        CliTool::Antigravity,
        CliTool::Local,
    ];

    /// Name of the executable.
    pub fn program(self) -> &'static str {
        match self {
            CliTool::Claude => "claude",
            CliTool::Codex => "codex",
            CliTool::Antigravity => "agy",
            CliTool::Local => "local",
        }
    }

    /// Models the picker offers, as `(value, label, note)`; an empty value is the tool's default.
    /// Claude Code cannot list its models: each version here answered on a Claude plan
    /// (2026-12-27); the first three always mean the newest one.
    pub fn models(self) -> &'static [(&'static str, &'static str, &'static str)] {
        match self {
            CliTool::Claude => &[
                (
                    "opus",
                    "Opus (newest)",
                    "Most capable, uses more of your plan",
                ),
                ("sonnet", "Sonnet (newest)", "Balanced, for everyday work"),
                ("haiku", "Haiku (newest)", "Fastest"),
                ("claude-opus-5-6", "Opus 5.6", ""),
                ("claude-opus-5-5", "Opus 5.5", ""),
                ("claude-opus-5", "Opus 5", ""),
                ("claude-opus-4-8", "Opus 4.8", ""),
                ("claude-opus-4-7", "Opus 4.7", ""),
                ("claude-opus-4-6", "Opus 4.6", ""),
                ("claude-sonnet-5-6", "Sonnet 5.6", ""),
                ("claude-sonnet-5-5", "Sonnet 5.5", ""),
                ("claude-sonnet-5", "Sonnet 5", ""),
                ("claude-sonnet-4-6", "Sonnet 4.6", ""),
                ("claude-haiku-5-5", "Haiku 5.5", ""),
                ("claude-haiku-4-5", "Haiku 4.5", ""),
            ],
            CliTool::Codex => &[("", "Codex default", "The model set in Codex")],
            // Antigravity's own list depends on the account: see `parse_models`.
            CliTool::Antigravity => &[("", "Gemini default", "The model set in Antigravity")],
            // The server's own list: see `local::models`.
            CliTool::Local => &[],
        }
    }

    /// Arguments that list the account's models, for tools that offer a list.
    pub fn models_args(self) -> Option<&'static [&'static str]> {
        (self == CliTool::Antigravity).then_some(&["models"])
    }

    /// Read that list: `id<TAB>name` per line; anything else is ignored.
    pub fn parse_models(stdout: &str) -> Vec<(String, String)> {
        stdout
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(id, name)| (id.trim().to_string(), name.trim().to_string()))
            .filter(|(id, name)| is_model_id(id) && !name.is_empty())
            .collect()
    }

    /// Whether `model` may be passed to the tool.
    fn accepts_model(self, model: &str) -> bool {
        self.models().iter().any(|(value, ..)| *value == model)
            || (self == CliTool::Antigravity && is_model_id(model))
    }

    /// Whether the instructions are sent at the start of a session (no flag takes them).
    pub fn instructions_in_prompt(self) -> bool {
        self != CliTool::Claude
    }

    /// What goes to standard input for `prompt`.
    pub fn stdin(self, prompt: &str) -> String {
        match self {
            CliTool::Antigravity => format!(
                "{}\n",
                serde_json::json!({ "event": "user", "message": { "content": prompt } })
            ),
            _ => prompt.to_string(),
        }
    }

    /// Arguments of one non-interactive turn. The prompt goes to standard input. With
    /// `app_tools` (the app's own executable) the Takeforge MCP server is the one thing the tool
    /// may act through; without it the model only talks. Antigravity takes the server from
    /// files in its working folder instead: see [`agy_plugin`].
    pub fn turn_args(
        self,
        model: &str,
        session: Option<&str>,
        instructions: &str,
        app_tools: Option<&str>,
    ) -> Result<Vec<String>, &'static str> {
        if !self.accepts_model(model) {
            return Err("unknown model");
        }
        if session.is_some_and(|s| !is_session_id(s)) {
            return Err("unreadable conversation id");
        }
        let text = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        Ok(match self {
            CliTool::Local => return Err("the local model is not a program"),
            CliTool::Claude => {
                let mut args = text(&[
                    "-p",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--include-partial-messages",
                    "--strict-mcp-config",
                    "--tools",
                    "",
                ]);
                match app_tools {
                    // `--safe-mode` would also switch MCP off, so the user's own settings,
                    // commands and memory are left out one by one instead.
                    Some(server) => {
                        let config = serde_json::json!({ "mcpServers": { "takeforge": {
                            "command": server,
                            "args": ["--mcp-bridge"],
                            "env": { "TAKEFORGE_BRIDGE": "${TAKEFORGE_BRIDGE}" },
                        }}});
                        args.extend(text(&[
                            "--setting-sources=",
                            "--disable-slash-commands",
                            "--mcp-config",
                            &config.to_string(),
                            "--allowedTools",
                            "mcp__takeforge",
                        ]));
                    }
                    None => args.push("--safe-mode".into()),
                }
                args.extend(text(&[
                    "--model",
                    model,
                    "--append-system-prompt",
                    instructions,
                ]));
                if let Some(id) = session {
                    args.extend(text(&["--resume", id]));
                }
                args
            }
            CliTool::Codex => {
                let mut args = text(&[
                    "exec",
                    "--json",
                    "--sandbox",
                    "read-only",
                    "--skip-git-repo-check",
                ]);
                if let Some(server) = app_tools {
                    // For this turn only; the user's own Codex settings are not written.
                    // `approve`: the app asks the user itself, and nothing could answer Codex.
                    let quoted = Value::from(server).to_string();
                    for setting in [
                        format!("command={quoted}"),
                        r#"args=["--mcp-bridge"]"#.to_string(),
                        r#"env_vars=["TAKEFORGE_BRIDGE"]"#.to_string(),
                        "tool_timeout_sec=3600".to_string(),
                        r#"default_tools_approval_mode="approve""#.to_string(),
                    ] {
                        args.push("-c".into());
                        args.push(format!("mcp_servers.takeforge.{setting}"));
                    }
                }
                if !model.is_empty() {
                    args.extend(text(&["--model", model]));
                }
                if let Some(id) = session {
                    args.extend(text(&["resume", id]));
                }
                args.push("-".into());
                args
            }
            CliTool::Antigravity => {
                let mut args = text(&[
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--sandbox",
                    "--disable-slash-commands",
                    "--settings",
                    match app_tools {
                        Some(_) => AGY_APP_TOOLS,
                        None => AGY_DENY,
                    },
                ]);
                if !model.is_empty() {
                    args.extend(text(&["--model", model]));
                }
                if let Some(id) = session {
                    args.extend(text(&["--conversation", id]));
                }
                args
            }
        })
    }

    /// Read one line of the JSON stream; lines that say nothing to the user give no event.
    pub fn parse_line(self, line: &str) -> Vec<CliEvent> {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
            return Vec::new();
        };
        let kind = v["type"].as_str().unwrap_or_default();
        match self {
            CliTool::Claude => claude_event(kind, &v),
            CliTool::Codex => codex_event(kind, &v),
            CliTool::Antigravity => agy_event(&v),
            CliTool::Local => Vec::new(),
        }
    }

    /// Arguments that ask the tool whether it is signed in.
    pub fn status_args(self) -> &'static [&'static str] {
        match self {
            CliTool::Claude => &["auth", "status", "--json"],
            CliTool::Codex => &["login", "status"],
            CliTool::Antigravity => &["login", "--status"],
            CliTool::Local => &[],
        }
    }

    /// Reduce the status command's output to a three-way answer.
    pub fn parse_status(self, success: bool, stdout: &str, stderr: &str) -> SignIn {
        match self {
            CliTool::Claude => match serde_json::from_str::<Value>(stdout)
                .ok()
                .and_then(|v| v["loggedIn"].as_bool())
            {
                Some(true) if success => SignIn::SignedIn,
                Some(false) => SignIn::SignedOut,
                _ => SignIn::Unknown,
            },
            CliTool::Local => SignIn::Unknown,
            // Only the exit code is read: the output names the account.
            CliTool::Antigravity if success => SignIn::SignedIn,
            CliTool::Antigravity => SignIn::SignedOut,
            CliTool::Codex => {
                let mut lines = stdout.lines().chain(stderr.lines()).map(str::trim);
                if lines
                    .clone()
                    .any(|l| l.eq_ignore_ascii_case("not logged in"))
                {
                    SignIn::SignedOut
                } else if success && lines.any(|l| l.starts_with("Logged in using ")) {
                    SignIn::SignedIn
                } else {
                    SignIn::Unknown
                }
            }
        }
    }

    /// Arguments that make the tool print its own `/usage` readout and exit (ADR-0012). `None`
    /// where no such headless form is known. The call costs no tokens.
    pub fn usage_args(self) -> Option<&'static [&'static str]> {
        match self {
            CliTool::Claude => Some(&["-p", "/usage", "--output-format", "json"]),
            CliTool::Antigravity => Some(&["-p", "/usage"]),
            CliTool::Codex | CliTool::Local => None,
        }
    }

    /// Read the usage meters out of what [`CliTool::usage_args`] printed. Lines that do not look
    /// like a meter are ignored, so a changed output format yields an empty list, not a wrong one.
    pub fn parse_usage(self, stdout: &str) -> Vec<UsageMeter> {
        match self {
            CliTool::Claude => {
                let text = serde_json::from_str::<Value>(stdout)
                    .ok()
                    .and_then(|v| v["result"].as_str().map(str::to_owned))
                    .unwrap_or_default();
                text.lines().filter_map(parse_claude_meter).collect()
            }
            CliTool::Antigravity => stdout.lines().filter_map(parse_agy_meter).collect(),
            CliTool::Codex | CliTool::Local => Vec::new(),
        }
    }

    /// Arguments that start the tool's own sign-in (it opens the provider's page).
    pub fn login_args(self) -> &'static [&'static str] {
        match self {
            CliTool::Claude => &["auth", "login"],
            CliTool::Codex | CliTool::Antigravity => &["login"],
            CliTool::Local => &[],
        }
    }

    /// The provider's official installer as `(program, args)`, where one is documented.
    pub fn installer(self, windows: bool) -> Option<(&'static str, Vec<&'static str>)> {
        let shell = |script| ("/bin/bash", vec!["-c", script]);
        match (self, windows) {
            (CliTool::Claude, false) => Some(shell(
                "set -o pipefail; curl -fsSL https://claude.ai/install.sh | bash",
            )),
            (CliTool::Claude, true) => Some((
                "powershell",
                vec![
                    "-NoProfile",
                    "-Command",
                    "irm https://claude.ai/install.ps1 | iex",
                ],
            )),
            (CliTool::Codex, false) => Some(shell(
                "set -o pipefail; curl -fsSL https://chatgpt.com/codex/install.sh | sh",
            )),
            (CliTool::Codex, true) => None,
            (CliTool::Antigravity, false) => Some(shell(
                "set -o pipefail; curl -fsSL https://antigravity.google/cli/install.sh | bash",
            )),
            (CliTool::Antigravity, true) => Some((
                "powershell",
                vec![
                    "-NoProfile",
                    "-Command",
                    "irm https://antigravity.google/cli/install.ps1 | iex",
                ],
            )),
            (CliTool::Local, _) => None,
        }
    }
}

fn claude_event(kind: &str, v: &Value) -> Vec<CliEvent> {
    match kind {
        "system" if v["subtype"] == "init" => v["session_id"]
            .as_str()
            .map(|id| CliEvent::Session(id.into()))
            .into_iter()
            .collect(),
        "stream_event" if v["event"]["delta"]["type"] == "text_delta" => v["event"]["delta"]
            ["text"]
            .as_str()
            .map(|t| CliEvent::Delta(t.into()))
            .into_iter()
            .collect(),
        "result" => {
            let failed = v["is_error"].as_bool().unwrap_or(false);
            let message = failed.then(|| {
                v["result"]
                    .as_str()
                    .or_else(|| v["subtype"].as_str())
                    .unwrap_or("the request failed")
                    .to_string()
            });
            vec![CliEvent::Done(message)]
        }
        _ => Vec::new(),
    }
}

fn codex_event(kind: &str, v: &Value) -> Vec<CliEvent> {
    let message = |v: &Value| {
        v["message"]
            .as_str()
            .or_else(|| v["error"]["message"].as_str())
            .unwrap_or("the request failed")
            .to_string()
    };
    match kind {
        "thread.started" => v["thread_id"]
            .as_str()
            .map(|id| CliEvent::Session(id.into()))
            .into_iter()
            .collect(),
        "item.completed" if v["item"]["type"] == "agent_message" => v["item"]["text"]
            .as_str()
            .map(|t| CliEvent::Message(t.into()))
            .into_iter()
            .collect(),
        "turn.completed" => vec![CliEvent::Done(None)],
        "turn.failed" | "error" => vec![CliEvent::Done(Some(message(v)))],
        _ => Vec::new(),
    }
}

/// Session settings for Antigravity: every acting tool is denied (deny wins over the user's
/// own allow rules). Used when the model is only to talk (the writing helper).
const AGY_DENY: &str = r#"{"permissions":{"deny":["command(*)","write_file(*)","read_file(*)","read_url(*)","mcp(*)"]}}"#;

/// With the app's tools: only they are allowed; everything else stays denied. A headless run
/// cannot ask, so whatever is not allowed here is refused.
const AGY_APP_TOOLS: &str = r#"{"permissions":{"allow":["mcp(takeforge_takeforge/*)"],"deny":["command(*)","write_file(*)","read_file(*)","read_url(*)"]}}"#;

/// The files that give Antigravity the app's tools, as `(path in its working folder, content)`.
/// The working folder is Takeforge's own, so no setting of the user's is touched.
pub fn agy_plugin(server: &str) -> [(&'static str, String); 2] {
    let config = serde_json::json!({ "mcpServers": { "takeforge": {
        "command": server,
        "args": ["--mcp-bridge"],
        // Its default is 3 minutes; a tool waits for the user's permission and long builds.
        "timeoutSeconds": 3600,
    }}});
    [
        (
            ".agents/plugins/takeforge/plugin.json",
            r#"{"name":"takeforge"}"#.to_string(),
        ),
        (
            ".agents/plugins/takeforge/mcp_config.json",
            config.to_string(),
        ),
    ]
}

fn agy_event(v: &Value) -> Vec<CliEvent> {
    match v["event"].as_str().unwrap_or_default() {
        "init" => v["conversation_id"]
            .as_str()
            .map(|id| CliEvent::Session(id.into()))
            .into_iter()
            .collect(),
        "step_update" if v["step_update"]["step_type"] == "agent_response" => v["step_update"]
            ["text_delta"]
            .as_str()
            .map(|t| CliEvent::Delta(t.into()))
            .into_iter()
            .collect(),
        "result" => {
            let result = &v["result"];
            let error = (result["status"] != "SUCCESS").then(|| {
                result["error"]
                    .as_str()
                    .filter(|e| !e.is_empty())
                    .unwrap_or("the request failed")
                    .to_string()
            });
            // The whole answer, in case no pieces came before it.
            result["response"]
                .as_str()
                .filter(|r| !r.is_empty())
                .map(|r| CliEvent::Final(r.into()))
                .into_iter()
                .chain([CliEvent::Done(error)])
                .collect()
        }
        _ => Vec::new(),
    }
}

fn is_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
}

/// Session ids are passed back as arguments: letters, digits and dashes only, never a flag.
pub fn is_session_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Environment variables not handed to the tool: keys and tokens (it must use its own sign-in),
/// endpoint overrides, and the markers of an outer Claude Code session. Where the tool keeps its
/// settings (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`) stays.
pub fn is_scrubbed_env(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    if name == "CLAUDE_CONFIG_DIR" || name == "CODEX_HOME" {
        return false;
    }
    [
        "ANTHROPIC_",
        "CLAUDE",
        "OPENAI_",
        "CODEX_",
        "GEMINI_",
        "GOOGLE_",
        "AGY_",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

#[cfg(test)]
mod tests {
    #[test]
    fn claude_usage_meters_are_read_and_the_rest_is_dropped() {
        let out = serde_json::json!({ "result": "You are currently using your subscription\n\nCurrent session: 5% used · 15m of 5h · resets Dec 19 at 10:50pm (Europe/Istanbul)\nCurrent week (all models): 71% used · day 6 of 7 · resets Dec 21 at 4pm (Europe/Istanbul)\n\nLast 24h · 222 requests\n  76%  Start fresh when you switch tasks" })
            .to_string();
        let meters = CliTool::Claude.parse_usage(&out);
        assert_eq!(meters.len(), 2);
        assert_eq!(meters[0].label, "Session");
        assert_eq!(meters[0].percent_used, 5);
        assert_eq!(
            meters[0].resets.as_deref(),
            Some("Dec 19 at 10:50pm (Europe/Istanbul)")
        );
        assert_eq!(meters[1].label, "Week (all models)");
        assert_eq!(meters[1].percent_used, 71);
    }

    #[test]
    fn antigravity_remaining_becomes_used() {
        let out = "Gemini Models\tWeekly Limit Remaining\t88%\t2026-12-23T15:12:53Z\n";
        let meters = CliTool::Antigravity.parse_usage(out);
        assert_eq!(
            meters,
            vec![UsageMeter {
                label: "Gemini Models · Weekly Limit".into(),
                percent_used: 12,
                resets: Some("2026-12-23T15:12:53Z".into()),
            }]
        );
    }

    #[test]
    fn unknown_output_gives_no_meters_and_codex_has_no_usage_call() {
        assert!(CliTool::Claude.parse_usage("not json").is_empty());
        assert!(CliTool::Claude
            .parse_usage("{\"result\":\"nothing here\"}")
            .is_empty());
        assert!(CliTool::Antigravity
            .parse_usage("Some prose, no tabs")
            .is_empty());
        assert!(CliTool::Codex.usage_args().is_none());
        assert!(CliTool::Claude.usage_args().is_some());
    }

    use super::*;

    #[test]
    fn claude_turns_have_no_tools_and_resume_by_id() {
        let args = CliTool::Claude
            .turn_args("sonnet", Some("1fbb-e88c"), "be brief", None)
            .expect("args");
        let tools = args.iter().position(|a| a == "--tools").expect("--tools");
        assert_eq!(args[tools + 1], "");
        assert!(args.contains(&"--safe-mode".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("1fbb-e88c"));
        assert!(!args.iter().any(|a| a.contains("dangerously")));
    }

    #[test]
    fn app_tools_are_the_only_tools_claude_gets() {
        let args = CliTool::Claude
            .turn_args("opus", None, "", Some("/Applications/Takeforge"))
            .expect("args");
        let tools = args.iter().position(|a| a == "--tools").expect("--tools");
        assert_eq!(args[tools + 1], "");
        assert!(args.contains(&"--strict-mcp-config".to_string()));
        assert!(args.contains(&"--setting-sources=".to_string()));
        assert!(args
            .windows(2)
            .any(|w| w == ["--allowedTools", "mcp__takeforge"]));
        let at = args
            .iter()
            .position(|a| a == "--mcp-config")
            .expect("config");
        let config: Value = serde_json::from_str(&args[at + 1]).expect("json");
        assert_eq!(config["mcpServers"]["takeforge"]["args"][0], "--mcp-bridge");
        assert!(!args.iter().any(|a| a.contains("dangerously")));
    }

    #[test]
    fn codex_turns_are_read_only_and_read_the_prompt_from_stdin() {
        let args = CliTool::Codex
            .turn_args("", Some("abc-1"), "", None)
            .expect("args");
        assert!(args.windows(2).any(|w| w == ["--sandbox", "read-only"]));
        assert!(args.windows(2).any(|w| w == ["resume", "abc-1"]));
        assert_eq!(args.last().map(String::as_str), Some("-"));
    }

    #[test]
    fn models_and_session_ids_cannot_smuggle_arguments() {
        assert!(CliTool::Claude
            .turn_args("--debug", None, "", None)
            .is_err());
        let args = CliTool::Claude
            .turn_args("claude-opus-5-5", None, "", None)
            .expect("a listed version");
        assert!(args.windows(2).any(|w| w == ["--model", "claude-opus-5-5"]));
        assert!(CliTool::Claude
            .turn_args("claude-opus-5-7", None, "", None)
            .is_err());
        assert!(CliTool::Claude
            .turn_args("opus", Some("--dangerously-skip-permissions"), "", None)
            .is_err());
        assert!(!is_session_id("a b"));
    }

    #[test]
    fn claude_stream_is_read() {
        let t = CliTool::Claude;
        assert_eq!(
            t.parse_line(r#"{"type":"system","subtype":"init","session_id":"s-1","tools":[]}"#),
            [CliEvent::Session("s-1".into())]
        );
        assert_eq!(
            t.parse_line(
                r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"ok"}}}"#
            ),
            [CliEvent::Delta("ok".into())]
        );
        assert_eq!(
            t.parse_line(r#"{"type":"result","is_error":false,"result":"ok"}"#),
            [CliEvent::Done(None)]
        );
        assert_eq!(
            t.parse_line(r#"{"type":"result","is_error":true,"result":"limit reached"}"#),
            [CliEvent::Done(Some("limit reached".into()))]
        );
        assert!(t.parse_line("not json").is_empty());
    }

    #[test]
    fn codex_stream_is_read() {
        let t = CliTool::Codex;
        assert_eq!(
            t.parse_line(r#"{"type":"thread.started","thread_id":"t-1"}"#),
            [CliEvent::Session("t-1".into())]
        );
        assert_eq!(
            t.parse_line(
                r#"{"type":"item.completed","item":{"type":"agent_message","text":"hi"}}"#
            ),
            [CliEvent::Message("hi".into())]
        );
        assert_eq!(
            t.parse_line(r#"{"type":"turn.failed","error":{"message":"no plan"}}"#),
            [CliEvent::Done(Some("no plan".into()))]
        );
    }

    #[test]
    fn sign_in_is_a_three_way_answer() {
        let c = CliTool::Claude;
        assert_eq!(
            c.parse_status(true, r#"{"loggedIn":true,"email":"x"}"#, ""),
            SignIn::SignedIn
        );
        assert_eq!(
            c.parse_status(false, r#"{"loggedIn":false}"#, ""),
            SignIn::SignedOut
        );
        assert_eq!(c.parse_status(false, "boom", ""), SignIn::Unknown);
        let x = CliTool::Codex;
        assert_eq!(
            x.parse_status(false, "", "Not logged in"),
            SignIn::SignedOut
        );
        assert_eq!(
            x.parse_status(true, "Logged in using ChatGPT", ""),
            SignIn::SignedIn
        );
    }

    #[test]
    fn antigravity_runs_with_every_acting_tool_denied() {
        let t = CliTool::Antigravity;
        let args = t
            .turn_args("gemini-4-hydrogen-high", Some("133f-1594"), "", None)
            .expect("args");
        let settings = args
            .iter()
            .position(|a| a == "--settings")
            .expect("settings");
        let rules: Value = serde_json::from_str(&args[settings + 1]).expect("json");
        for tool in ["command", "write_file", "read_file", "read_url", "mcp"] {
            let rule = format!("{tool}(*)");
            assert!(rules["permissions"]["deny"]
                .as_array()
                .is_some_and(|d| d.iter().any(|r| r == &rule)));
        }
        assert!(!args.iter().any(|a| a.contains("dangerously")));
        assert!(t.turn_args("--prompt", None, "", None).is_err());
        assert_eq!(
            t.stdin("a \"b\"\nc"),
            "{\"event\":\"user\",\"message\":{\"content\":\"a \\\"b\\\"\\nc\"}}\n"
        );
    }

    #[test]
    fn antigravity_stream_and_models_are_read() {
        let t = CliTool::Antigravity;
        assert_eq!(
            t.parse_line(r#"{"event":"init","conversation_id":"c-1","init":{}}"#),
            [CliEvent::Session("c-1".into())]
        );
        assert_eq!(
            t.parse_line(
                r#"{"event":"step_update","step_update":{"step_type":"agent_response","text_delta":"hi"}}"#
            ),
            [CliEvent::Delta("hi".into())]
        );
        assert_eq!(
            t.parse_line(
                r#"{"event":"result","result":{"status":"ERROR","response":"","error":"quota"}}"#
            ),
            [CliEvent::Done(Some("quota".into()))]
        );
        assert_eq!(
            CliTool::parse_models("Fetching available models...\ngemini-x\tGemini X\n"),
            [("gemini-x".to_string(), "Gemini X".to_string())]
        );
    }

    #[test]
    fn token_variables_are_never_passed_on() {
        for name in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDECODE",
            "OPENAI_API_KEY",
            "CODEX_API_KEY",
            "GEMINI_API_KEY",
            "GOOGLE_APPLICATION_CREDENTIALS",
        ] {
            assert!(is_scrubbed_env(name), "{name}");
        }
        for name in ["PATH", "HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
            assert!(!is_scrubbed_env(name), "{name}");
        }
    }

    #[test]
    fn codex_is_given_the_app_tools_for_the_turn_only() {
        let args = CliTool::Codex
            .turn_args("", Some("abc-1"), "", Some("/Applications/Take forge"))
            .expect("args");
        assert!(
            args.contains(&r#"mcp_servers.takeforge.command="/Applications/Take forge""#.into())
        );
        assert!(args.contains(&"mcp_servers.takeforge.tool_timeout_sec=3600".into()));
        assert!(args.windows(2).any(|w| w == ["--sandbox", "read-only"]));
        assert!(args.ends_with(&["resume".into(), "abc-1".into(), "-".into()]));
    }

    #[test]
    fn antigravity_may_use_the_app_tools_and_nothing_else() {
        let args = CliTool::Antigravity
            .turn_args("", None, "", Some("/app"))
            .expect("args");
        let settings = args
            .iter()
            .position(|a| a == "--settings")
            .and_then(|i| args.get(i + 1))
            .expect("settings");
        let settings: Value = serde_json::from_str(settings).expect("json");
        assert_eq!(
            settings["permissions"]["allow"],
            serde_json::json!(["mcp(takeforge_takeforge/*)"])
        );
        for denied in ["command(*)", "write_file(*)", "read_file(*)", "read_url(*)"] {
            assert!(settings["permissions"]["deny"]
                .as_array()
                .is_some_and(|d| d.iter().any(|v| v == denied)));
        }
        let [_, (path, config)] = agy_plugin("/app");
        assert!(path.ends_with("takeforge/mcp_config.json"));
        let config: Value = serde_json::from_str(&config).expect("json");
        assert_eq!(config["mcpServers"]["takeforge"]["command"], "/app");
        assert_eq!(config["mcpServers"]["takeforge"]["timeoutSeconds"], 3600);
    }
}
