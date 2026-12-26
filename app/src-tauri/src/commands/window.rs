//! Commands about the main window.

use tauri::{Runtime, WebviewWindow};

use crate::error::CmdError;

/// Shows the window, which starts hidden: the page calls it after its first paint
/// (SPEC-11 §4.11). A failure is only logged: a hidden page has nobody to tell about it.
#[tauri::command]
#[specta::specta]
pub async fn show_window<R: Runtime>(window: WebviewWindow<R>) -> Result<(), CmdError> {
    crate::window::show(&window);
    Ok(())
}
