//! Takeforge desktop entry point.
//!
//! The shell wires windows, IPC commands, shared state and the media-worker supervisor; all
//! product behaviour lives in the workspace crates and the worker (AGENTS.md map).

// Hide the extra console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(feature = "personal-cli")]
mod bridge;
mod channels;
#[cfg(feature = "personal-cli")]
mod chat;
mod claude_scene;
#[cfg(feature = "personal-cli")]
mod cli_provider;
mod commands;
mod engine;
mod english;
mod gemini;
mod ideas;
mod jobs;
mod keys;
mod looks;
mod media_env;
mod models;
#[cfg(feature = "personal-cli")]
mod permission;
mod pictures;
mod quit;
mod settings;
#[cfg(feature = "personal-cli")]
mod tools;
mod updater;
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

/// A folder the installer ships as an app resource (`bundle.resources`, TF-00119): the copy in
/// the app's resource folder when there is one, else the repository's (`tauri dev`, tests).
pub(crate) fn resource_or_source(app: &tauri::App, resource: &str, source: &str) -> PathBuf {
    app.path()
        .resource_dir()
        .ok()
        .map(|dir| dir.join(resource))
        .filter(|dir| dir.is_dir())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(source))
}

/// Directory that holds the `takeforge_worker` Python package.
fn worker_package_dir(app: &tauri::App) -> PathBuf {
    resource_or_source(app, "worker", "../../../workers/media")
}

fn main() {
    // Started by a CLI as its MCP server: carry bytes, open no window.
    #[cfg(feature = "personal-cli")]
    if std::env::args().any(|a| a == "--mcp-bridge") {
        std::process::exit(i32::from(bridge::run().is_err()));
    }
    let builder = tauri::Builder::default().on_window_event(quit::on_window_event);
    #[cfg(target_os = "macos")]
    let builder = builder.menu(quit::menu).on_menu_event(quit::on_menu_event);
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // One process-wide heavy-job lock shared by every command (PERFORMANCE.md rule 2).
        .manage(HeavyJobLock::new())
        .manage(write::WriteRuns::default())
        .manage(gemini::GeminiState::default())
        .manage(english::English::default())
        .setup(|app| {
            let settings_path = app.path().app_config_dir()?.join("pipeline.json");
            let settings = PipelineSettings::load_or_detect(&settings_path);
            let handle = app.handle().clone();
            let worker = Worker::new(Arc::new(move |line| {
                let _ = handle.emit("worker-log", line);
            }));
            let package_dir = worker_package_dir(app);
            models::set_pack_dir(resource_or_source(
                app,
                "packs/youtube-short-howto",
                "../../../packs/youtube-short-howto",
            ));
            let spec = settings.worker_spec(&package_dir);
            commands::allow_output(app.handle(), &settings);
            gemini::clean_downloads(app.handle());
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
            updater::update_check,
            updater::update_install,
            keys::key_status,
            keys::key_set,
            keys::key_remove,
            models::models_get,
            models::models_save,
            models::models_test,
            usage::usage_get,
            usage::usage_video,
            usage::usage_report,
            english::cast_look,
            english::set_text_choices,
            write::write_scenario,
            write::write_unfinished,
            write::write_stop,
            commands::get_pipeline_settings,
            commands::save_pipeline_settings,
            commands::suggest_python,
            commands::pipeline_health,
            commands::list_jobs,
            channels::channels,
            channels::channels_repair,
            channels::channel_save,
            channels::channel_delete,
            channels::job_library,
            commands::check_topic,
            commands::create_job,
            looks::looks,
            looks::set_look,
            looks::set_language,
            commands::scenario_prompt,
            commands::job_topic,
            commands::save_scenario,
            commands::saved_scenario,
            commands::repair_scenario,
            commands::drop_review_edit,
            commands::check_job,
            commands::cast_entities,
            commands::cast_words,
            commands::save_cast,
            commands::reveal_job,
            commands::save_video_copy,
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
            chat::chat_translate,
            #[cfg(feature = "personal-cli")]
            chat::chat_permission,
            #[cfg(feature = "personal-cli")]
            chat::chat_answer,
            #[cfg(feature = "personal-cli")]
            chat::chat_drawn,
            #[cfg(feature = "personal-cli")]
            chat::chat_list,
            #[cfg(feature = "personal-cli")]
            chat::chat_load,
            commands::upload_text,
            commands::carousel_make,
            commands::save_published,
            commands::save_upload_text,
            commands::video_style,
            commands::voice_sample,
            commands::save_video_style,
            commands::open_youtube_studio,
            commands::open_privacy_settings,
            gemini::gemini_open,
            gemini::gemini_browsers,
            gemini::video_services,
            claude_scene::claude_scene_draw,
            claude_scene::claude_scene_clip,
            claude_scene::claude_scene_working,
            ideas::topic_ideas,
            pictures::pictures,
            pictures::picture_idea,
            pictures::picture_draw,
            pictures::picture_keep,
            pictures::picture_choose,
            pictures::picture_reveal,
            pictures::picture_copy,
            pictures::picture_delete,
            media_env::media_env_status,
            media_env::media_env_install,
            engine::engine_create,
            commands::cancel_job,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start the Takeforge window")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                quit::stop_worker(app);
            }
        });
}
