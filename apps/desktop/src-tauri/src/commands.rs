//! IPC commands exposed to the UI. Each one has a typed twin in `src/lib/ipc.ts`.

use serde::Serialize;
use takeforge_core::HeavyJobLock;

/// Basic app status for the UI header.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    name: &'static str,
    version: &'static str,
    heavy_job_running: bool,
}

/// Return the app name, version and whether a heavy job is running.
#[tauri::command]
pub fn app_info(lock: tauri::State<'_, HeavyJobLock>) -> AppInfo {
    AppInfo {
        name: "Takeforge",
        version: env!("CARGO_PKG_VERSION"),
        heavy_job_running: lock.is_busy(),
    }
}
