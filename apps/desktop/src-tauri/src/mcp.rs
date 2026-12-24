//! Settings → MCP servers (TF-00103, M4): the user's own MCP servers, their tools and the
//! Ask / Allow / Deny rules.
//!
//! **Owns:** `<app data>/mcp.json` (servers in the common `mcpServers` shape) and
//! `<app data>/mcp-permissions.json`, and the keychain entries `mcp/<server>/<VAR>`.
//! **Never:** writes an `env` value to a file, returns one to the UI, or logs it: on import every
//! value moves to the keychain and the file keeps only the variable names (with empty values).
//! **Invariants:** a server starts only when the user presses Test (and, later, when a step uses
//! it); Test stops it again at once.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Serialize;
use takeforge_mcp_host::{Decision, McpConfig, McpHost, PermissionPolicy, Transport};
use takeforge_store::{KeychainSecretStore, SecretStore};
use tauri::{AppHandle, Manager};

fn data_file(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(name))
}

fn load_config(app: &AppHandle) -> Result<McpConfig, String> {
    let path = data_file(app, "mcp.json")?;
    match std::fs::read_to_string(&path) {
        Ok(text) => McpConfig::from_json(&text).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(McpConfig::default()),
        Err(e) => Err(format!("Could not read the MCP servers: {e}")),
    }
}

fn save_json(app: &AppHandle, name: &str, value: &impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(data_file(app, name)?, text).map_err(|e| format!("Could not save: {e}"))
}

fn load_policy(app: &AppHandle) -> Result<PermissionPolicy, String> {
    match std::fs::read_to_string(data_file(app, "mcp-permissions.json")?) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(PermissionPolicy::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn secret_name(server: &str, var: &str) -> String {
    format!("mcp/{server}/{var}")
}

async fn keychain<T: Send + 'static>(
    f: impl FnOnce(KeychainSecretStore) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(KeychainSecretStore::new()))
        .await
        .map_err(|e| format!("The keychain task failed: {e}"))?
}

fn keychain_error(e: impl std::fmt::Display) -> String {
    format!("The system keychain refused: {e}. Unlock it and try again.")
}

/// Move every `env` value of `config` out (into the returned list) and leave empty values.
fn split_secrets(config: &mut McpConfig) -> Vec<(String, String)> {
    let mut secrets = Vec::new();
    for (name, server) in &mut config.servers {
        if let Transport::Stdio { env, .. } = &mut server.transport {
            for (var, value) in env.iter_mut() {
                if !value.is_empty() {
                    secrets.push((secret_name(name, var), std::mem::take(value)));
                }
            }
        }
    }
    secrets
}

/// One server as Settings shows it: never an `env` value.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerView {
    name: String,
    /// "local" or "internet".
    kind: &'static str,
    /// The command line (local) or the URL (internet).
    target: String,
    /// Names of the variables kept in the keychain.
    secrets: Vec<String>,
    disabled: bool,
    /// The server's default rule.
    decision: Decision,
}

/// What the MCP page shows.
#[derive(Debug, Serialize)]
pub struct McpView {
    servers: Vec<ServerView>,
    /// Per-tool rules (`server__tool` → decision).
    tools: BTreeMap<String, Decision>,
}

fn view(config: &McpConfig, policy: &PermissionPolicy) -> McpView {
    let servers = config
        .servers
        .iter()
        .map(|(name, s)| {
            let (kind, target, secrets) = match &s.transport {
                Transport::Stdio { command, args, env } => (
                    "local",
                    std::iter::once(command.as_str())
                        .chain(args.iter().map(String::as_str))
                        .collect::<Vec<_>>()
                        .join(" "),
                    env.keys().cloned().collect(),
                ),
                Transport::Http { url } => ("internet", url.clone(), Vec::new()),
            };
            ServerView {
                name: name.clone(),
                kind,
                target,
                secrets,
                disabled: s.disabled,
                decision: policy.servers.get(name).copied().unwrap_or_default(),
            }
        })
        .collect();
    McpView {
        servers,
        tools: policy.tools.clone(),
    }
}

/// The MCP page.
#[tauri::command]
pub async fn mcp_list(app: AppHandle) -> Result<McpView, String> {
    Ok(view(&load_config(&app)?, &load_policy(&app)?))
}

/// Add the servers of a pasted `{"mcpServers": {...}}` config (same names are replaced).
#[tauri::command]
pub async fn mcp_import(app: AppHandle, json: String) -> Result<McpView, String> {
    let mut pasted = McpConfig::from_json(json.trim()).map_err(|e| {
        format!("That is not an MCP config: {e}. Paste the JSON with \"mcpServers\" in it.")
    })?;
    if pasted.servers.is_empty() {
        return Err("The config has no servers under \"mcpServers\".".into());
    }
    let secrets = split_secrets(&mut pasted);
    keychain(move |store| {
        for (name, value) in &secrets {
            store.set(name, value).map_err(keychain_error)?;
        }
        Ok(())
    })
    .await?;
    let mut config = load_config(&app)?;
    config.servers.extend(pasted.servers);
    save_json(&app, "mcp.json", &config)?;
    Ok(view(&config, &load_policy(&app)?))
}

/// Remove a server, its keychain entries and its rules.
#[tauri::command]
pub async fn mcp_remove(app: AppHandle, name: String) -> Result<McpView, String> {
    let mut config = load_config(&app)?;
    let Some(server) = config.servers.remove(&name) else {
        return Err(format!("There is no MCP server called \"{name}\"."));
    };
    if let Transport::Stdio { env, .. } = server.transport {
        let names: Vec<String> = env.keys().map(|v| secret_name(&name, v)).collect();
        keychain(move |store| {
            for n in &names {
                store.delete(n).map_err(keychain_error)?;
            }
            Ok(())
        })
        .await?;
    }
    let mut policy = load_policy(&app)?;
    policy.servers.remove(&name);
    policy
        .tools
        .retain(|k, _| !k.starts_with(&format!("{name}__")));
    save_json(&app, "mcp.json", &config)?;
    save_json(&app, "mcp-permissions.json", &policy)?;
    Ok(view(&config, &policy))
}

/// Set the rule for a whole server (`tool` empty) or one of its tools.
#[tauri::command]
pub async fn mcp_set_permission(
    app: AppHandle,
    server: String,
    tool: Option<String>,
    decision: Decision,
) -> Result<McpView, String> {
    let config = load_config(&app)?;
    if !config.servers.contains_key(&server) {
        return Err(format!("There is no MCP server called \"{server}\"."));
    }
    let mut policy = load_policy(&app)?;
    match tool.filter(|t| !t.is_empty()) {
        Some(t) => {
            policy.tools.insert(format!("{server}__{t}"), decision);
        }
        None => {
            policy.servers.insert(server, decision);
        }
    }
    save_json(&app, "mcp-permissions.json", &policy)?;
    Ok(view(&config, &policy))
}

/// A tool as Test lists it.
#[derive(Debug, Serialize)]
pub struct ToolView {
    name: String,
    description: String,
}

/// The config of one server with its `env` values filled from the keychain, for starting it.
pub(crate) async fn with_secrets(app: &AppHandle, name: &str) -> Result<McpConfig, String> {
    let mut config = load_config(app)?;
    config.servers.retain(|n, _| n == name);
    let Some(server) = config.servers.get_mut(name) else {
        return Err(format!("There is no MCP server called \"{name}\"."));
    };
    if let Transport::Stdio { env, .. } = &mut server.transport {
        let wanted: Vec<String> = env.keys().cloned().collect();
        let server_name = name.to_owned();
        let values = keychain(move |store| {
            wanted
                .into_iter()
                .map(|var| {
                    let v = store
                        .get(&secret_name(&server_name, &var))
                        .map_err(keychain_error)?;
                    Ok((var, v.unwrap_or_default()))
                })
                .collect::<Result<Vec<_>, String>>()
        })
        .await?;
        env.extend(values);
    }
    Ok(config)
}

/// Start a server, list its tools and stop it again.
#[tauri::command]
pub async fn mcp_test(app: AppHandle, name: String) -> Result<Vec<ToolView>, String> {
    let host = McpHost::new(with_secrets(&app, &name).await?);
    let tools = host.tools(&name).await;
    host.stop_all().await;
    Ok(tools
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|t| ToolView {
            name: t.name,
            description: t.description,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_values_leave_the_config_and_names_stay() {
        let mut cfg = McpConfig::from_json(
            r#"{"mcpServers": {"search": {"command": "npx", "args": ["s"], "env": {"API_KEY": "sk-123", "EMPTY": ""}}}}"#,
        )
        .expect("config");
        let secrets = split_secrets(&mut cfg);
        assert_eq!(
            secrets,
            [("mcp/search/API_KEY".to_owned(), "sk-123".to_owned())]
        );
        let text = serde_json::to_string(&cfg).expect("json");
        assert!(!text.contains("sk-123"));
        assert!(text.contains("API_KEY"));
        let v = view(&cfg, &PermissionPolicy::default());
        assert_eq!(v.servers[0].secrets, ["API_KEY", "EMPTY"]);
        assert_eq!(v.servers[0].target, "npx s");
        assert_eq!(v.servers[0].decision, Decision::Ask);
    }
}
