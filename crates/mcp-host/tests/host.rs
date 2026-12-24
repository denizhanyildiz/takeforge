//! The host against a real stdio server (a tiny Python MCP server, `tests/fake_server.py`).

use std::path::PathBuf;

use serde_json::json;
use takeforge_mcp_host::{Decision, HostError, McpConfig, McpHost};

fn python() -> &'static str {
    if cfg!(windows) {
        "python"
    } else {
        "python3"
    }
}

fn host(idle: u64) -> McpHost {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fake_server.py");
    let config = json!({"mcpServers": {
        "fake": {"command": python(), "args": [script], "idle_timeout_secs": idle},
        "off": {"command": python(), "disabled": true},
        "web": {"url": "https://example.com/mcp"}
    }});
    McpHost::new(McpConfig::from_json(&config.to_string()).expect("config"))
}

#[tokio::test]
async fn lists_and_calls_tools_on_a_real_server_started_on_first_use() {
    let host = host(120);
    assert!(host.running().await.is_empty());
    let tools = host.tools("fake").await.expect("tools");
    assert_eq!(
        tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["echo", "fail"]
    );
    assert_eq!(host.running().await, ["fake"]);
    let out = host
        .call("fake", "echo", json!({"text": "hello"}), Decision::Allow)
        .await
        .expect("call");
    assert_eq!(out.text, "hello");
    assert!(!out.is_error);
    let failed = host
        .call("fake", "fail", json!({}), Decision::Allow)
        .await
        .expect("call");
    assert!(failed.is_error);
    host.stop_all().await;
    assert!(host.running().await.is_empty());
}

#[tokio::test]
async fn nothing_runs_without_permission_and_idle_servers_stop() {
    let host = host(0);
    let ask = host.call("fake", "echo", json!({}), Decision::Ask).await;
    assert!(matches!(ask, Err(HostError::NeedsApproval(_))));
    let deny = host.call("fake", "echo", json!({}), Decision::Deny).await;
    assert!(matches!(deny, Err(HostError::Denied(_))));
    assert!(
        host.running().await.is_empty(),
        "a refused call must not start the server"
    );
    host.tools("fake").await.expect("tools");
    host.stop_idle().await;
    assert!(host.running().await.is_empty());
}

#[tokio::test]
async fn disabled_unknown_and_remote_servers_give_plain_errors() {
    let host = host(120);
    assert!(matches!(
        host.tools("off").await,
        Err(HostError::Disabled(_))
    ));
    assert!(matches!(
        host.tools("nope").await,
        Err(HostError::UnknownServer(_))
    ));
    assert!(matches!(
        host.tools("web").await,
        Err(HostError::HttpNotYet(_))
    ));
}
