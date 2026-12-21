//! The user's own signed-in `claude`, `codex` or `agy` as a model route for the text engine
//! (TF-00076, ADR-0008 route 4; personal builds only).
//!
//! **Owns:** an [`LlmProvider`] that runs the CLI once per step with no tools (the model only
//! writes), sends the rules and the question on standard input, and reads the reply.
//! **Never:** opens the tool's credentials, passes token variables on (the shared `command`
//! scrubs them), keeps a process after the step, or lets the model act on the computer.
//! **Invariants:** one process per call, killed with its children if the call is dropped; the
//! engine asks for JSON and checks the reply itself, so a chatty answer is a `Schema` error
//! there, not here.
// The engine is wired to these routes in TF-00067; until then only the Models screen reaches them.
#![allow(dead_code)]
// shortcut: the CLIs do not report token counts to us, so usage is estimated at 4 characters per
// token (in and out). Good enough for the per-run limit; read the tool's own counts if it ever
// exposes them in its JSON stream.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use takeforge_providers::cli::CliTool;
use takeforge_providers::{
    Caps, ChatRequest, ChatResponse, LlmProvider, ProviderError, Role, Usage,
};
use tokio::sync::Notify;

use crate::chat::{command, run_turn};

/// How long one step may run before it is given up (a slow account can take minutes).
const STEP_LIMIT: Duration = Duration::from_secs(600);

/// Short fixed instruction; the long rules travel in the prompt, not on the command line (a
/// Windows command line is limited to about 32,000 characters).
const INSTRUCTIONS: &str = "You are the writing engine inside Takeforge. Do not use tools. \
Reply with exactly what the task asks for and nothing else.";

/// One CLI as a provider.
pub struct CliProvider {
    tool: CliTool,
    id: String,
    program: PathBuf,
    cwd: PathBuf,
    /// Arguments before the tool's own (empty in the app; a test points `program` at `sh`).
    launcher: Vec<String>,
}

impl CliProvider {
    /// `program` is the installed tool, `cwd` an empty folder so no project is picked up.
    pub fn new(tool: CliTool, program: PathBuf, cwd: PathBuf) -> Self {
        Self {
            tool,
            id: format!("cli:{}", tool.program()),
            program,
            cwd,
            launcher: Vec::new(),
        }
    }
}

/// The text sent on standard input: instructions (for tools without a flag for them), rules,
/// the question, and the JSON schema when one is asked for.
fn prompt_of(tool: CliTool, req: &ChatRequest) -> String {
    let mut parts: Vec<String> = Vec::new();
    if tool.instructions_in_prompt() {
        parts.push(INSTRUCTIONS.to_owned());
    }
    parts.extend(req.system.iter().map(|b| b.text.clone()));
    for m in &req.messages {
        let who = match m.role {
            Role::User => "",
            Role::Assistant => "Earlier answer: ",
            Role::Tool => "Tool result: ",
        };
        parts.push(format!("{who}{}", m.content));
    }
    if let Some(schema) = &req.response_schema {
        parts.push(format!(
            "Reply with one JSON object that follows this JSON Schema. No explanation, no markdown fence.\n{schema}"
        ));
    }
    parts.join("\n\n")
}

fn estimate(text: &str) -> u32 {
    u32::try_from(text.chars().count() / 4 + 1).unwrap_or(u32::MAX)
}

/// The tool's own error text as a provider error: a sign-in problem is `Auth`.
fn error_of(id: &str, message: &str) -> ProviderError {
    let m = message.to_lowercase();
    if [
        "sign in",
        "signed in",
        "log in",
        "login",
        "not authenticated",
        "unauthorized",
        "/login",
    ]
    .iter()
    .any(|k| m.contains(k))
    {
        ProviderError::Auth {
            provider: id.to_owned(),
        }
    } else if m.contains("rate limit") || m.contains("usage limit") || m.contains("quota") {
        ProviderError::RateLimited {
            provider: id.to_owned(),
            retry_after_secs: None,
        }
    } else {
        ProviderError::Transport(if message.trim().is_empty() {
            "the tool gave no answer".into()
        } else {
            message.trim().to_owned()
        })
    }
}

#[async_trait]
impl LlmProvider for CliProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn caps(&self) -> Caps {
        Caps {
            tools: false,
            json_schema: false,
            vision: false,
            prompt_cache: false,
            max_context_tokens: 200_000,
        }
    }

    async fn complete(&self, req: ChatRequest) -> Result<ChatResponse, ProviderError> {
        if !req.tools.is_empty() {
            return Err(ProviderError::Unsupported("tools"));
        }
        let mut args = self.launcher.clone();
        args.extend(
            self.tool
                .turn_args(&req.model, None, INSTRUCTIONS, None)
                .map_err(|e| {
                    ProviderError::Transport(format!("cannot start {}: {e}", self.tool.program()))
                })?,
        );
        let prompt = prompt_of(self.tool, &req);
        let cmd = command(&self.program, &args, &self.cwd);
        let stop = Notify::new();
        let turn =
            tokio::time::timeout(STEP_LIMIT, run_turn(self.tool, cmd, &prompt, &stop, |_| {}))
                .await
                .map_err(|_| ProviderError::Transport("the tool took too long to answer".into()))?
                .map_err(|e| {
                    ProviderError::Transport(format!(
                        "could not start {}: {e}",
                        self.tool.program()
                    ))
                })?;
        if turn.stopped {
            return Err(ProviderError::Cancelled);
        }
        if let Some(message) = &turn.error {
            return Err(error_of(&self.id, message));
        }
        if turn.text.trim().is_empty() {
            return Err(error_of(&self.id, ""));
        }
        let usage = Usage {
            input_tokens: estimate(&prompt),
            output_tokens: estimate(&turn.text),
            ..Usage::default()
        };
        Ok(ChatResponse {
            text: turn.text,
            tool_calls: Vec::new(),
            usage,
        })
    }
}

/// The tool behind a route id such as `cli:claude`.
pub fn tool_of(provider: &str) -> Option<CliTool> {
    let name = provider.strip_prefix("cli:")?;
    [CliTool::Claude, CliTool::Codex, CliTool::Antigravity]
        .into_iter()
        .find(|t| t.program() == name)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use serde_json::json;
    use takeforge_providers::{Message, SystemBlock};

    use super::*;

    fn request() -> ChatRequest {
        ChatRequest {
            model: "sonnet".into(),
            system: vec![SystemBlock {
                text: "RULES".into(),
                cacheable: true,
            }],
            messages: vec![Message {
                role: Role::User,
                content: "Topic: tea".into(),
            }],
            response_schema: Some(json!({"type": "object"})),
            max_output_tokens: 100,
            ..ChatRequest::default()
        }
    }

    #[test]
    fn the_prompt_has_rules_question_and_schema_and_instructions_only_where_needed() {
        let p = prompt_of(CliTool::Claude, &request());
        assert!(p.starts_with("RULES") && p.contains("Topic: tea") && p.contains("JSON Schema"));
        assert!(p.contains(r#"{"type":"object"}"#));
        assert!(prompt_of(CliTool::Codex, &request()).starts_with("You are the writing engine"));
    }

    #[test]
    fn the_tools_errors_become_the_right_provider_errors() {
        assert!(matches!(
            error_of("cli:claude", "Please run /login"),
            ProviderError::Auth { .. }
        ));
        assert!(matches!(
            error_of("cli:claude", "Usage limit reached"),
            ProviderError::RateLimited { .. }
        ));
        assert!(
            matches!(error_of("cli:claude", "boom"), ProviderError::Transport(m) if m == "boom")
        );
        assert!(
            matches!(error_of("cli:claude", " "), ProviderError::Transport(m) if m.contains("no answer"))
        );
    }

    #[cfg(unix)]
    fn provider(dir: &std::path::Path, body: &str) -> CliProvider {
        std::fs::create_dir_all(dir).unwrap();
        let script = dir.join("claude.sh");
        std::fs::write(&script, body).unwrap();
        let mut p = CliProvider::new(CliTool::Claude, "/bin/sh".into(), dir.to_path_buf());
        p.launcher = vec![script.display().to_string()];
        p
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_step_runs_the_tool_once_and_returns_its_text_with_estimated_usage() {
        let dir = std::env::temp_dir().join(format!("tf-cli-ok-{}", std::process::id()));
        let p = provider(
            &dir,
            r#"cat > /dev/null
printf '%s\n' '{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"{\"ok\":true}"}}}'
printf '%s\n' '{"type":"result","is_error":false}'
"#,
        );
        let out = p.complete(request()).await.unwrap();
        assert_eq!(out.text, r#"{"ok":true}"#);
        assert!(out.usage.input_tokens > 0 && out.usage.output_tokens > 0);
        assert_eq!(p.id(), "cli:claude");
        let mut with_tools = request();
        with_tools.tools = vec![takeforge_providers::ToolSpec {
            name: "t".into(),
            description: String::new(),
            input_schema: json!({}),
        }];
        assert!(matches!(
            p.complete(with_tools).await,
            Err(ProviderError::Unsupported("tools"))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_step_says_why_and_a_signed_out_tool_is_an_auth_error() {
        let dir = std::env::temp_dir().join(format!("tf-cli-bad-{}", std::process::id()));
        let p = provider(
            &dir,
            r#"cat > /dev/null
printf '%s\n' '{"type":"result","is_error":true,"result":"Not logged in. Please run /login"}'
"#,
        );
        assert!(matches!(
            p.complete(request()).await,
            Err(ProviderError::Auth { .. })
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
