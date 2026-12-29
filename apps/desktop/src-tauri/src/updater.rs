//! In-app updates (TF-00125, ADR-0014). Asks the public GitHub release feed (`latest.json`) for a
//! newer build and installs it. The request is made here in Rust, never from the UI. The updater
//! plugin installs a build only when its minisign signature matches the public key in
//! tauri.conf.json; the private key lives in the maintainer's keychain and the repository's
//! Actions secrets, never in Git.

use std::time::Duration;

use serde::Serialize;
use takeforge_core::{HeavyJobKind, HeavyJobLock};
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::write::WriteRuns;

/// A newer build the feed offers.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

/// The release feed; must equal the endpoint in tauri.conf.json (a test checks it).
const FEED: &str =
    "https://github.com/denizhanyildiz/takeforge/releases/latest/download/latest.json";

fn failed(e: tauri_plugin_updater::Error) -> String {
    format!("Updates could not be checked ({e}). Check the internet connection and try again.")
}

/// The newer build on offer. The feed answering without a manifest (404: no release published
/// yet) counts as "nothing newer"; any other failure is an error the user sees.
async fn available(app: &AppHandle) -> Result<Option<Update>, String> {
    match app.updater().map_err(failed)?.check().await {
        // The plugin reports every non-2xx answer as ReleaseNotFound, so ask the feed once more to
        // tell "no release" (404) from a server problem (403, 5xx) that must not read as "newest".
        Err(tauri_plugin_updater::Error::ReleaseNotFound) => no_release(feed_status().await),
        other => other.map_err(failed),
    }
}

async fn feed_status() -> Result<u16, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let answer = client.get(FEED).send().await.map_err(|e| e.to_string())?;
    Ok(answer.status().as_u16())
}

/// `Ok(None)` when the feed has no release (404); otherwise a plain error.
fn no_release(status: Result<u16, String>) -> Result<Option<Update>, String> {
    match status {
        Ok(404) => Ok(None),
        // The feed answers now, so the first answer was a passing problem.
        Ok(200..=299) => Err("Updates could not be checked just now. Try again.".into()),
        Ok(code) => Err(format!(
            "Updates could not be checked: the update server answered {code}. Try again later."
        )),
        Err(e) => Err(format!(
            "Updates could not be checked ({e}). Check the internet connection and try again."
        )),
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
pub async fn update_install(
    app: AppHandle,
    lock: State<'_, HeavyJobLock>,
    runs: State<'_, WriteRuns>,
) -> Result<(), String> {
    let not_writing = || {
        if runs.is_busy() {
            Err("A scenario is being written. Install the update when it is finished.")
        } else if crate::claude_scene::is_busy() {
            Err("A scene is being drawn. Install the update when it is finished.")
        } else {
            Ok(())
        }
    };
    not_writing()?;
    // Restarting would kill the video being made; held to the restart so none starts meanwhile.
    let _permit = lock
        .try_acquire(HeavyJobKind::AppUpdate)
        .ok_or("A video is being made. Install the update when it is finished.")?;
    let Some(update) = available(&app).await? else {
        return Err("This is already the newest version.".into());
    };
    let failed = |e| format!("The update could not be installed ({e}). Try again.");
    let bytes = update.download(|_, _| {}, || {}).await.map_err(failed)?;
    not_writing()?; // one may have been started during the download
    update.install(bytes).map_err(failed)?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::{no_release, FEED};

    /// Only a missing manifest means "nothing newer"; a refused or broken server is an error.
    #[test]
    fn only_a_missing_feed_reads_as_newest() {
        assert!(matches!(no_release(Ok(404)), Ok(None)));
        assert!(no_release(Ok(200))
            .err()
            .is_some_and(|e| e.contains("just now")));
        for code in [403, 500, 503] {
            assert!(no_release(Ok(code))
                .err()
                .is_some_and(|e| e.contains(&code.to_string())));
        }
        assert!(no_release(Err("timed out".into()))
            .err()
            .is_some_and(|e| e.contains("internet")));
    }

    /// The shipped config must point at the public feed and carry the public key, and must not
    /// demand update artifacts (a local build has no private key; the release workflow turns
    /// them on).
    #[test]
    fn config_points_at_the_release_feed() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json");
        let updater = &conf["plugins"]["updater"];
        assert_eq!(updater["endpoints"][0], FEED);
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
