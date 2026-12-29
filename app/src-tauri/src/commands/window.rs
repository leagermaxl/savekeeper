//! Commands about the main window.

use tauri::{AppHandle, Runtime, State, WebviewWindow};

use crate::error::CmdError;
use crate::state::AppState;
use crate::{closing, taskbar};

/// Shows the window, which starts hidden: the page calls it after its first paint
/// (SPEC-11 §4.11). A failure is only logged: a hidden page has nobody to tell about it.
#[tauri::command]
#[specta::specta]
pub async fn show_window<R: Runtime>(window: WebviewWindow<R>) -> Result<(), CmdError> {
    crate::window::show(&window);
    Ok(())
}

/// The page shows the question of `sk://close-requested`. Without this answer a system dialog
/// asks (SPEC-11 §4.18).
#[tauri::command]
#[specta::specta]
pub async fn close_request_shown(state: State<'_, AppState>) -> Result<(), CmdError> {
    state.closing.shown();
    Ok(())
}

/// The user agrees to stop the job: stops it, waits for its end for up to 2 seconds and ends the
/// program. Does nothing without a question, or if the job is over by now.
#[tauri::command]
#[specta::specta]
pub async fn confirm_close<R: Runtime>(app: AppHandle<R>) -> Result<(), CmdError> {
    closing::confirm(&app).await;
    Ok(())
}

/// The user has left the screen with the error of a scan or a backup: the taskbar icon forgets
/// it (SPEC-11 §4.18).
#[tauri::command]
#[specta::specta]
pub async fn clear_taskbar_error<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<(), CmdError> {
    state.jobs.forget_error();
    taskbar::update(&app);
    Ok(())
}
