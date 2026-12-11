//! # takeforge-mcp-host
//!
//! Takeforge is the MCP *host*: it connects to user-configured MCP servers and lets any model
//! (cloud or local) call their tools through `takeforge-providers` tool specs.
//!
//! **Owns:** server configuration (import of the common `mcpServers` JSON shape), permission
//! decisions, and — from M3 — the `rmcp` client sessions (stdio + streamable HTTP).
//! **Never:** runs a tool without a [`permission::Decision`], keeps an idle server process alive
//! past its idle timeout, or sends a tool's full schema to a step that did not ask for it.

pub mod config;
pub mod permission;

pub use config::{ConfigError, McpConfig, ServerConfig, Transport};
pub use permission::{Decision, PermissionPolicy};
