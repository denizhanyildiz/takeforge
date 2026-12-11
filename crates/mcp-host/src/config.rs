//! MCP server configuration.
//!
//! Accepts the `{"mcpServers": {...}}` shape used by Claude Desktop, Cursor and others, so users
//! can paste an existing config. Each server is either a local command (stdio) or a URL
//! (streamable HTTP).

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default time a server may sit unused before Takeforge stops it (PERFORMANCE.md rule 1).
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(120);

/// How to reach a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Transport {
    /// Spawn a local process and speak MCP over its stdin/stdout.
    Stdio {
        /// Executable.
        command: String,
        /// Arguments.
        #[serde(default)]
        args: Vec<String>,
        /// Extra environment; the process otherwise starts with a minimal environment.
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    /// Connect to a remote server over streamable HTTP.
    Http {
        /// Endpoint URL.
        url: String,
    },
}

/// One configured server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConfig {
    /// Transport details.
    #[serde(flatten)]
    pub transport: Transport,
    /// Seconds of inactivity before the server is stopped.
    #[serde(default = "default_idle_secs")]
    pub idle_timeout_secs: u64,
    /// Disabled servers are kept in the config but never started.
    #[serde(default)]
    pub disabled: bool,
}

fn default_idle_secs() -> u64 {
    DEFAULT_IDLE_TIMEOUT.as_secs()
}

/// The full set of servers, keyed by user-chosen name (sorted for stable UI and diffs).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct McpConfig {
    /// Servers by name.
    #[serde(rename = "mcpServers", default)]
    pub servers: BTreeMap<String, ServerConfig>,
}

/// Errors when reading a config.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Not valid JSON or not the expected shape.
    #[error("invalid MCP config: {0}")]
    Parse(#[from] serde_json::Error),
    /// Server names become tool namespaces (`server__tool`), so they must be simple.
    #[error("invalid server name `{0}`: use letters, digits, '-' or '_'")]
    BadName(String),
}

impl McpConfig {
    /// Parse and validate a config in the common `mcpServers` JSON shape.
    pub fn from_json(json: &str) -> Result<Self, ConfigError> {
        let config: Self = serde_json::from_str(json)?;
        if let Some(bad) = config.servers.keys().find(|name| !is_valid_name(name)) {
            return Err(ConfigError::BadName(bad.clone()));
        }
        Ok(config)
    }
}

fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("__")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_desktop_shape() {
        let json = r#"{"mcpServers": {
            "files": {"command": "npx", "args": ["-y", "some-fs-server", "/tmp"]},
            "remote": {"url": "https://example.com/mcp", "disabled": true}
        }}"#;
        let cfg = McpConfig::from_json(json).expect("valid config");
        assert!(matches!(
            cfg.servers["files"].transport,
            Transport::Stdio { .. }
        ));
        assert_eq!(cfg.servers["files"].idle_timeout_secs, 120);
        assert!(matches!(
            cfg.servers["remote"].transport,
            Transport::Http { .. }
        ));
        assert!(cfg.servers["remote"].disabled);
    }

    #[test]
    fn rejects_names_that_break_namespacing() {
        let json = r#"{"mcpServers": {"a__b": {"url": "https://x"}}}"#;
        assert!(matches!(
            McpConfig::from_json(json),
            Err(ConfigError::BadName(_))
        ));
    }
}
