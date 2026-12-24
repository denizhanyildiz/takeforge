//! Running MCP servers: start on first use, list tools, call a tool, stop when idle (TF-00102).
//!
//! **Owns:** one `rmcp` client session per configured server, started lazily.
//! **Never:** calls a tool without a [`Decision`] of `Allow` (an `Ask` must be answered by the
//! user first), passes the app's environment to a server (it gets PATH, HOME and its own `env`
//! only), or keeps a session past its idle timeout once [`McpHost::stop_idle`] runs.
//! **Invariants:** stdio servers only for now; an HTTP server answers with
//! [`HostError::HttpNotYet`].

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::Value;
use thiserror::Error;
use tokio::process::Command;
use tokio::sync::Mutex;

use crate::{Decision, McpConfig, ServerConfig, Transport};

/// What a tool offers, as a step and the UI need it.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolInfo {
    /// Tool name as the server names it.
    pub name: String,
    /// One-line description (may be empty).
    pub description: String,
    /// JSON Schema of the arguments.
    pub input_schema: Value,
}

/// A tool's answer: its text blocks joined, and whether the server marked it an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    /// Text content, blocks separated by a blank line.
    pub text: String,
    /// The server reported the call as failed (the model should see it as such).
    pub is_error: bool,
}

/// Why a server or tool could not be used. Messages are shown to the user.
#[derive(Debug, Error)]
pub enum HostError {
    /// No server of that name in the config.
    #[error("There is no MCP server called \"{0}\".")]
    UnknownServer(String),
    /// The server is switched off.
    #[error("The MCP server \"{0}\" is switched off.")]
    Disabled(String),
    /// Remote servers come in a later step.
    #[error("The MCP server \"{0}\" is on the internet; Takeforge connects to local servers only for now.")]
    HttpNotYet(String),
    /// The server could not be started or did not complete the handshake.
    #[error("The MCP server \"{server}\" did not start: {reason}")]
    Start {
        /// Server name.
        server: String,
        /// What went wrong.
        reason: String,
    },
    /// A request to a running server failed.
    #[error("The MCP server \"{server}\" did not answer: {reason}")]
    Request {
        /// Server name.
        server: String,
        /// What went wrong.
        reason: String,
    },
    /// The user (or a rule) said no.
    #[error("The tool \"{0}\" is not allowed.")]
    Denied(String),
    /// The call needs the user's answer first.
    #[error("The tool \"{0}\" needs your permission first.")]
    NeedsApproval(String),
}

struct Session {
    client: RunningService<RoleClient, ()>,
    last_used: Instant,
    idle: Duration,
}

/// The MCP host: the config and the sessions of servers in use.
pub struct McpHost {
    config: McpConfig,
    sessions: Mutex<HashMap<String, Session>>,
}

impl McpHost {
    /// A host over `config`; nothing starts until a server is used.
    pub fn new(config: McpConfig) -> Self {
        Self {
            config,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    fn server(&self, name: &str) -> Result<&ServerConfig, HostError> {
        let server = self
            .config
            .servers
            .get(name)
            .ok_or_else(|| HostError::UnknownServer(name.to_owned()))?;
        if server.disabled {
            return Err(HostError::Disabled(name.to_owned()));
        }
        Ok(server)
    }

    async fn start(name: &str, server: &ServerConfig) -> Result<Session, HostError> {
        let Transport::Stdio { command, args, env } = &server.transport else {
            return Err(HostError::HttpNotYet(name.to_owned()));
        };
        let mut cmd = Command::new(command);
        cmd.args(args).env_clear();
        // A clean environment (ARCHITECTURE §5): only what finding programs needs, plus the
        // server's own variables from the config.
        for key in ["PATH", "HOME", "USERPROFILE", "SYSTEMROOT", "TEMP", "TMP"] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        cmd.envs(env);
        let start_err = |reason: String| HostError::Start {
            server: name.to_owned(),
            reason,
        };
        let transport = TokioChildProcess::new(cmd).map_err(|e| start_err(e.to_string()))?;
        let client = ().serve(transport).await.map_err(|e| start_err(e.to_string()))?;
        Ok(Session {
            client,
            last_used: Instant::now(),
            idle: Duration::from_secs(server.idle_timeout_secs),
        })
    }

    /// Run `f` on the server's session, starting it first when it is not running.
    async fn with_session<T, F>(&self, name: &str, f: F) -> Result<T, HostError>
    where
        F: AsyncFnOnce(&RunningService<RoleClient, ()>) -> Result<T, String>,
    {
        let server = self.server(name)?;
        let mut sessions = self.sessions.lock().await;
        if !sessions.contains_key(name) {
            let session = Self::start(name, server).await?;
            sessions.insert(name.to_owned(), session);
        }
        let session = sessions
            .get_mut(name)
            .ok_or_else(|| HostError::UnknownServer(name.to_owned()))?;
        session.last_used = Instant::now();
        f(&session.client)
            .await
            .map_err(|reason| HostError::Request {
                server: name.to_owned(),
                reason,
            })
    }

    /// The tools a server offers (starts it if needed).
    pub async fn tools(&self, server: &str) -> Result<Vec<ToolInfo>, HostError> {
        self.with_session(server, async |client| {
            let tools = client.list_all_tools().await.map_err(|e| e.to_string())?;
            Ok(tools
                .into_iter()
                .map(|t| ToolInfo {
                    name: t.name.into_owned(),
                    description: t.description.map(|d| d.into_owned()).unwrap_or_default(),
                    input_schema: Value::Object((*t.input_schema).clone()),
                })
                .collect())
        })
        .await
    }

    /// Call `tool` on `server` with `arguments` (a JSON object), if `decision` allows it.
    pub async fn call(
        &self,
        server: &str,
        tool: &str,
        arguments: Value,
        decision: Decision,
    ) -> Result<ToolOutput, HostError> {
        match decision {
            Decision::Deny => return Err(HostError::Denied(tool.to_owned())),
            Decision::Ask => return Err(HostError::NeedsApproval(tool.to_owned())),
            Decision::Allow => {}
        }
        let mut params = CallToolRequestParams::new(tool.to_owned());
        if let Value::Object(map) = arguments {
            params = params.with_arguments(map);
        }
        self.with_session(server, async move |client| {
            let result = client.call_tool(params).await.map_err(|e| e.to_string())?;
            let text = result
                .content
                .iter()
                .filter_map(|c| c.as_text().map(|t| t.text.as_str()))
                .collect::<Vec<_>>()
                .join("\n\n");
            Ok(ToolOutput {
                text,
                is_error: result.is_error.unwrap_or(false),
            })
        })
        .await
    }

    /// Names of the servers running now.
    pub async fn running(&self) -> Vec<String> {
        let mut names: Vec<String> = self.sessions.lock().await.keys().cloned().collect();
        names.sort();
        names
    }

    /// Stop every server unused for longer than its idle timeout (PERFORMANCE.md rule 1).
    pub async fn stop_idle(&self) {
        let now = Instant::now();
        let idle: Vec<Session> = {
            let mut sessions = self.sessions.lock().await;
            let names: Vec<String> = sessions
                .iter()
                .filter(|(_, s)| now.duration_since(s.last_used) >= s.idle)
                .map(|(n, _)| n.clone())
                .collect();
            names.iter().filter_map(|n| sessions.remove(n)).collect()
        };
        for session in idle {
            let _ = session.client.cancel().await;
        }
    }

    /// Stop every server (app exit, config change).
    pub async fn stop_all(&self) {
        let all: Vec<Session> = self.sessions.lock().await.drain().map(|(_, s)| s).collect();
        for session in all {
            let _ = session.client.cancel().await;
        }
    }
}
