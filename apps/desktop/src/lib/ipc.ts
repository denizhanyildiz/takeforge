/**
 * Typed wrappers around Tauri commands.
 *
 * The UI never talks to providers or the network directly: every call goes through the Rust
 * core (AGENTS.md map). Keep one function per Rust `#[tauri::command]`, with matching types.
 */
import { invoke } from "@tauri-apps/api/core";

/** Mirrors `AppInfo` in `src-tauri/src/commands.rs`. */
export interface AppInfo {
  name: string;
  version: string;
  heavyJobRunning: boolean;
}

export function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}
