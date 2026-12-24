//! Permissions for the Takeforge tools the user's own CLI may call (moved here from the removed
//! `mcp-host` crate, TF-00108): every tool call gets an explicit decision before it runs.
//!
//! Resolution order: per-tool override → per-server default → global default (`Ask`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What to do when a model wants to call a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    /// Ask the user each time (default).
    #[default]
    Ask,
    /// Run without asking.
    Allow,
    /// Never run; the model is told the tool is unavailable.
    Deny,
}

/// User-configured permission rules.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PermissionPolicy {
    /// Default per server name.
    #[serde(default)]
    pub servers: BTreeMap<String, Decision>,
    /// Overrides keyed by `server__tool`.
    #[serde(default)]
    pub tools: BTreeMap<String, Decision>,
}

impl PermissionPolicy {
    /// Decide for one tool of one server.
    pub fn decide(&self, server: &str, tool: &str) -> Decision {
        self.tools
            .get(&format!("{server}__{tool}"))
            .or_else(|| self.servers.get(server))
            .copied()
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_override_beats_server_default() {
        let mut p = PermissionPolicy::default();
        p.servers.insert("files".into(), Decision::Allow);
        p.tools.insert("files__delete".into(), Decision::Deny);
        assert_eq!(p.decide("files", "read"), Decision::Allow);
        assert_eq!(p.decide("files", "delete"), Decision::Deny);
        assert_eq!(p.decide("unknown", "x"), Decision::Ask);
    }
}
