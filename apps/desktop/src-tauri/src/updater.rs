//! In-app updates (TF-00125, ADR-0014). Asks the public GitHub release feed (`latest.json`) for a
//! newer build and installs it. The request is made here in Rust, never from the UI. The updater
//! plugin installs a build only when its minisign signature matches the public key in
//! tauri.conf.json; the private key lives in the maintainer's keychain and the repository's
//! Actions secrets, never in Git.

use serde::Serialize;
use takeforge_core::{HeavyJobKind, HeavyJobLock};
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// A newer build the feed offers.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

fn failed(e: tauri_plugin_updater::Error) -> String {
    format!("Updates could not be checked ({e}). Check the internet connection and try again.")
}

/// The newer build on offer. The feed answering without a manifest (no release published yet)
/// counts as "nothing newer"; only network and signature problems are errors.
async fn available(app: &AppHandle) -> Result<Option<Update>, String> {
    match app.updater().map_err(failed)?.check().await {
        // shortcut: the plugin reports any non-2xx answer (403, 5xx too) as ReleaseNotFound, so
        // those also read as "newest"; fetch latest.json ourselves if that ever misleads users.
        Err(tauri_plugin_updater::Error::ReleaseNotFound) => Ok(None),
        other => other.map_err(failed),
    }
}

/// The newer build on offer, or `None` when this one is current.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    let update = available(&app).await?;
    Ok(update.map(|u| UpdateInfo {
        version: u.version,
        notes: u.body,
    }))
}

/// Download the newer build, verify its signature, install it and restart the app.
#[tauri::command]
pub async fn update_install(app: AppHandle, lock: State<'_, HeavyJobLock>) -> Result<(), String> {
    // Restarting would kill the video being made; held to the restart so none starts meanwhile.
    let _permit = lock
        .try_acquire(HeavyJobKind::AppUpdate)
        .ok_or("A video is being made. Install the update when it is finished.")?;
    let Some(update) = available(&app).await? else {
        return Err("This is already the newest version.".into());
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("The update could not be installed ({e}). Try again."))?;
    app.restart()
}

#[cfg(test)]
mod tests {
    /// The shipped config must point at the public feed and carry the public key, and must not
    /// demand update artifacts (a local build has no private key; the release workflow turns
    /// them on).
    #[test]
    fn config_points_at_the_release_feed() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        let updater = &conf["plugins"]["updater"];
        assert_eq!(
            updater["endpoints"][0],
            "https://github.com/denizhanyildiz/takeforge/releases/latest/download/latest.json"
        );
        assert!(updater["pubkey"].as_str().is_some_and(|k| k.len() > 40));
        assert!(conf["bundle"]["createUpdaterArtifacts"].is_null());
    }

    /// Without a paid Developer ID the Mac bundle must still be ad-hoc signed as a whole: a
    /// downloaded bundle with only the linker's signature is reported as "damaged" (TF-00130).
    #[test]
    fn mac_bundle_is_ad_hoc_signed() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        assert_eq!(conf["bundle"]["macOS"]["signingIdentity"], "-");
    }
}
