//! Commands of the settings screen (SPEC-11 §4.1, §4.16).

use tauri::{AppHandle, Runtime, State};

use crate::error::CmdError;
use crate::folders::{self, RootState};
use crate::settings::{self, SettingChange, SettingsDto};
use crate::state::AppState;
use crate::window;

/// Everything the settings show.
#[tauri::command]
#[specta::specta]
pub async fn get_settings(state: State<'_, AppState>) -> Result<SettingsDto, CmdError> {
    state.command(settings::current(&state)).await
}

/// Changes one setting and saves it at once. If the file cannot be written, the old value
/// stays.
#[tauri::command]
#[specta::specta]
pub async fn change_setting<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    change: SettingChange,
) -> Result<SettingsDto, CmdError> {
    let changed = async {
        settings::change(&state, change).await?;
        window::apply_theme(&app, state.config().ui.theme);
        settings::current(&state).await
    };
    state.command(changed).await
}

/// State of every folder in `scan.extra_roots`, in the same order. Takes at most 2 seconds.
#[tauri::command]
#[specta::specta]
pub async fn check_extra_roots(state: State<'_, AppState>) -> Result<Vec<RootState>, CmdError> {
    let folders = state.config().scan.extra_roots.clone();
    Ok(folders::check(folders).await)
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
