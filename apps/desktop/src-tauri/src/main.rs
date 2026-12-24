//! Takeforge desktop entry point.
//!
//! The shell wires windows, IPC commands, shared state and the media-worker supervisor; all
//! product behaviour lives in the workspace crates and the worker (AGENTS.md map).

// Hide the extra console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "personal-cli")]
mod bridge;
#[cfg(feature = "personal-cli")]
mod chat;
mod claude_scene;
#[cfg(feature = "personal-cli")]
mod cli_provider;
mod commands;
mod engine;
mod gemini;
mod jobs;
mod keys;
mod mcp;
mod media_env;
mod models;
mod settings;
#[cfg(feature = "personal-cli")]
mod tools;
mod usage;
mod worker;
mod write;

use std::path::PathBuf;
use std::sync::Arc;

use settings::PipelineSettings;
use takeforge_core::HeavyJobLock;
use tauri::{Emitter, Manager};
use tokio::sync::Mutex;
use worker::Worker;

/// State shared by all commands. Holds no heavy resources: the worker starts on demand.
pub struct AppState {
    settings: Mutex<PipelineSettings>,
    /// Serialises `save_pipeline_settings` (file write + worker reconfigure + stored copy).
    settings_save: Mutex<()>,
    /// Held while "Install media tools" runs, so a second click cannot start a second install.
    media_setup: Mutex<()>,
    settings_path: PathBuf,
    worker: Worker,
    worker_package_dir: PathBuf,
}

/// Directory of the `takeforge_worker` Python package.
///
/// M1 runs from the repository (the app is used on the developer's Mac). M3 bundles the worker
/// as an app resource and resolves it through Tauri's resource directory instead.
fn worker_package_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../workers/media")
}

fn main() {
    // Started by a CLI as its MCP server: carry bytes, open no window.
    #[cfg(feature = "personal-cli")]
    if std::env::args().any(|a| a == "--mcp-bridge") {
        std::process::exit(i32::from(bridge::run().is_err()));
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // One process-wide heavy-job lock shared by every command (PERFORMANCE.md rule 2).
        .manage(HeavyJobLock::new())
        .manage(write::WriteRuns::default())
        .manage(gemini::GeminiState::default())
        .setup(|app| {
            let settings_path = app.path().app_config_dir()?.join("pipeline.json");
            let settings = PipelineSettings::load_or_detect(&settings_path);
            let handle = app.handle().clone();
            let worker = Worker::new(Arc::new(move |line| {
                let _ = handle.emit("worker-log", line);
            }));
            let package_dir = worker_package_dir();
            let spec = settings.worker_spec(&package_dir);
            commands::allow_output(app.handle(), &settings);
            tauri::async_runtime::block_on(worker.configure(spec));
            #[cfg(feature = "personal-cli")]
            app.manage(chat::ChatState::new(
                app.path().app_data_dir()?.join("chat"),
            ));
            app.manage(AppState {
                settings: Mutex::new(settings),
                settings_save: Mutex::new(()),
                media_setup: Mutex::new(()),
                settings_path,
                worker,
                worker_package_dir: package_dir,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            keys::key_status,
            keys::key_set,
            keys::key_remove,
            models::models_get,
            models::models_save,
            models::models_test,
            usage::usage_get,
            write::write_scenario,
            write::write_stop,
            commands::get_pipeline_settings,
            commands::save_pipeline_settings,
            commands::suggest_python,
            commands::pipeline_health,
            commands::list_jobs,
            commands::check_topic,
            commands::create_job,
            commands::scenario_prompt,
            commands::save_scenario,
            commands::saved_scenario,
            commands::check_job,
            commands::cast_entities,
            commands::save_cast,
            commands::reveal_job,
            commands::job_delete_info,
            commands::delete_job,
            commands::prepare_job,
            commands::narration,
            commands::clips,
            commands::clip_segments,
            commands::add_clip,
            commands::video,
            commands::assemble_job,
            #[cfg(feature = "personal-cli")]
            chat::chat_enabled,
            #[cfg(feature = "personal-cli")]
            chat::chat_set_enabled,
            #[cfg(feature = "personal-cli")]
            chat::chat_tools,
            #[cfg(feature = "personal-cli")]
            chat::chat_usage,
            #[cfg(feature = "personal-cli")]
            chat::chat_sign_in,
            #[cfg(feature = "personal-cli")]
            chat::chat_install,
            #[cfg(feature = "personal-cli")]
            chat::chat_cancel_setup,
            #[cfg(feature = "personal-cli")]
            chat::chat_send,
            #[cfg(feature = "personal-cli")]
            chat::chat_stop,
            #[cfg(feature = "personal-cli")]
            chat::chat_polish,
            #[cfg(feature = "personal-cli")]
            chat::chat_permission,
            #[cfg(feature = "personal-cli")]
            chat::chat_answer,
            #[cfg(feature = "personal-cli")]
            chat::chat_list,
            #[cfg(feature = "personal-cli")]
            chat::chat_load,
            commands::upload_text,
            commands::save_published,
            commands::open_youtube_studio,
            gemini::gemini_open,
            gemini::gemini_browsers,
            gemini::video_services,
            claude_scene::claude_scene_make,
            media_env::media_env_status,
            media_env::media_env_install,
            engine::engine_create,
            mcp::mcp_list,
            mcp::mcp_import,
            mcp::mcp_remove,
            mcp::mcp_set_permission,
            mcp::mcp_test,
            commands::cancel_job,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the Takeforge window");
}
