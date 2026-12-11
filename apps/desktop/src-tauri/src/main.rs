//! Takeforge desktop entry point.
//!
//! The shell only wires windows, IPC commands and shared state; all behaviour lives in the
//! workspace crates (AGENTS.md map).

// Hide the extra console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use takeforge_core::HeavyJobLock;

fn main() {
    tauri::Builder::default()
        // One process-wide heavy-job lock shared by every command (PERFORMANCE.md rule 2).
        .manage(HeavyJobLock::new())
        .invoke_handler(tauri::generate_handler![commands::app_info])
        .run(tauri::generate_context!())
        .expect("failed to start the Takeforge window");
}
