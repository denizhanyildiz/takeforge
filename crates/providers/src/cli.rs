//! The personal CLI route (ADR-0008 route 4): how the user's own, unmodified `claude` / `codex`
//! is started and how its JSON output is read.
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

/// One thing read from a line of the tool's JSON stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliEvent {
    /// Id to resume this conversation with.
    Session(String),
    /// The next piece of the answer.
    Delta(String),
    /// A whole message of the answer (tools that do not stream pieces).
    Message(String),
    /// The turn ended, with the tool's error message if it failed.
    Done(Option<String>),
}

impl CliTool {
    /// All tools, in the order the UI lists them.
    pub const ALL: [CliTool; 2] = [CliTool::Claude, CliTool::Codex];

    /// Name of the executable.
    pub fn program(self) -> &'static str {
        match self {
            CliTool::Claude => "claude",
            CliTool::Codex => "codex",
        }
    }

    /// Models the picker offers, as `(value, label, note)`; an empty value is the tool's default.
    pub fn models(self) -> &'static [(&'static str, &'static str, &'static str)] {
        match self {
            CliTool::Claude => &[
                ("opus", "Opus", "Most capable, uses more of your plan"),
                ("sonnet", "Sonnet", "Balanced, for everyday work"),
                ("haiku", "Haiku", "Fastest"),
            ],
            CliTool::Codex => &[("", "Codex default", "The model set in Codex")],
        }
    }

    /// Arguments of one non-interactive turn. The prompt goes to standard input. No tools, MCP
    /// servers or user customisations are switched on: in this version the model only talks.
    pub fn turn_args(
        self,
        model: &str,
        session: Option<&str>,
        instructions: &str,
    ) -> Result<Vec<String>, &'static str> {
        if !self.models().iter().any(|(value, ..)| *value == model) {
            return Err("unknown model");
        }
        if session.is_some_and(|s| !is_session_id(s)) {
            return Err("unreadable conversation id");
        }
        let text = |parts: &[&str]| parts.iter().map(|p| p.to_string()).collect::<Vec<_>>();
        Ok(match self {
            CliTool::Claude => {
                let mut args = text(&[
                    "-p",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--include-partial-messages",
                    "--safe-mode",
                    "--strict-mcp-config",
                    "--tools",
                    "",
                    "--model",
                    model,
                    "--append-system-prompt",
                    instructions,
                ]);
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
                if !model.is_empty() {
                    args.extend(text(&["--model", model]));
                }
                if let Some(id) = session {
                    args.extend(text(&["resume", id]));
                }
                args.push("-".into());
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
        }
    }

    /// Arguments that ask the tool whether it is signed in.
    pub fn status_args(self) -> &'static [&'static str] {
        match self {
            CliTool::Claude => &["auth", "status", "--json"],
            CliTool::Codex => &["login", "status"],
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

    /// Arguments that start the tool's own sign-in (it opens the provider's page).
    pub fn login_args(self) -> &'static [&'static str] {
        match self {
            CliTool::Claude => &["auth", "login"],
            CliTool::Codex => &["login"],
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
    ["ANTHROPIC_", "CLAUDE", "OPENAI_", "CODEX_"]
        .iter()
        .any(|p| name.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_turns_have_no_tools_and_resume_by_id() {
        let args = CliTool::Claude
            .turn_args("sonnet", Some("1fbb-e88c"), "be brief")
            .expect("args");
        let tools = args.iter().position(|a| a == "--tools").expect("--tools");
        assert_eq!(args[tools + 1], "");
        assert!(args.contains(&"--safe-mode".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("1fbb-e88c"));
        assert!(!args.iter().any(|a| a.contains("dangerously")));
    }

    #[test]
    fn codex_turns_are_read_only_and_read_the_prompt_from_stdin() {
        let args = CliTool::Codex
            .turn_args("", Some("abc-1"), "")
            .expect("args");
        assert!(args.windows(2).any(|w| w == ["--sandbox", "read-only"]));
        assert!(args.windows(2).any(|w| w == ["resume", "abc-1"]));
        assert_eq!(args.last().map(String::as_str), Some("-"));
    }

    #[test]
    fn models_and_session_ids_cannot_smuggle_arguments() {
        assert!(CliTool::Claude.turn_args("--debug", None, "").is_err());
        assert!(CliTool::Claude
            .turn_args("opus", Some("--dangerously-skip-permissions"), "")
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
    fn token_variables_are_never_passed_on() {
        for name in [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDECODE",
            "OPENAI_API_KEY",
            "CODEX_API_KEY",
        ] {
            assert!(is_scrubbed_env(name), "{name}");
        }
        for name in ["PATH", "HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME"] {
            assert!(!is_scrubbed_env(name), "{name}");
        }
    }
}
