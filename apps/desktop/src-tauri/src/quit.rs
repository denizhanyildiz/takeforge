//! Leaving the app while a long job runs (TF-00169): closing the main window or ⌘Q stops the media
//! worker, the scenario being written or the scene being drawn, so the user is asked first. With no such job nothing is asked, and logging out or
//! shutting the computer down is never held up.

use std::sync::atomic::{AtomicBool, Ordering};

use takeforge_core::HeavyJobLock;
use tauri::{AppHandle, Manager, Window, WindowEvent};
use tauri_plugin_dialog::{
    DialogExt, MessageDialogButtons, MessageDialogKind, MessageDialogResult,
};

use crate::{claude_scene, write::WriteRuns, AppState};

/// The question is on screen: a second ⌘Q does not open another one.
static ASKING: AtomicBool = AtomicBool::new(false);

const QUIT: &str = "Quit anyway";
const KEEP: &str = "Keep working";

/// Whether quitting now would stop work the user waits for: a long job, a scenario being
/// written, a scene being drawn, or the media tools install.
fn busy(app: &AppHandle) -> bool {
    app.state::<HeavyJobLock>().is_busy()
        || app.state::<WriteRuns>().is_busy()
        || claude_scene::is_busy()
        || app.state::<AppState>().media_setup.try_lock().is_err()
}

fn ask(app: &AppHandle) {
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    // Return presses the first button. On macOS that is the safe one. Elsewhere Esc and the
    // dialog's X count as the second, so there the safe one has to be second.
    let (first, second) = if cfg!(target_os = "macos") {
        (KEEP, QUIT)
    } else {
        (QUIT, KEEP)
    };
    let mut dialog = app
        .dialog()
        .message(
            "Takeforge is still working on something. If you quit now, that work stops and has to \
             be started again. Your finished steps are kept.",
        )
        .title("Quit Takeforge?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            first.into(),
            second.into(),
        ));
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.parent(&window);
    }
    let app = app.clone();
    dialog.show_with_result(move |answer| {
        ASKING.store(false, Ordering::SeqCst);
        if answer == MessageDialogResult::Custom(QUIT.into()) {
            app.exit(0);
        }
    });
}

/// Keep the main window open, and ask, while a long job runs.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == "main" && busy(window.app_handle()) {
            api.prevent_close();
            ask(window.app_handle());
        }
    }
}

/// The app ends, whichever way: the media worker must not go on (and change files) without it.
pub fn stop_worker(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        tauri::async_runtime::block_on(state.worker.stop());
    }
}

/// The standard menu with a Quit item of our own: the system's ends the app without telling it.
#[cfg(target_os = "macos")]
pub fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem};
    let menu = Menu::default(app)?;
    if let Some(first) = menu.items()?.first().and_then(|i| i.as_submenu().cloned()) {
        if let Some(last) = first.items()?.len().checked_sub(1) {
            first.remove_at(last)?;
        }
        first.append(&MenuItem::with_id(
            app,
            "quit",
            "Quit Takeforge",
            true,
            Some("Cmd+Q"),
        )?)?;
    }
    Ok(menu)
}

/// ⌘Q or the menu's Quit.
#[cfg(target_os = "macos")]
pub fn on_menu_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    if event.id() == "quit" {
        if busy(app) {
            ask(app);
        } else {
            app.exit(0);
        }
    }
}
