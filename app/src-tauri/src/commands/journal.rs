//! The Journal screen (SPEC-11 §4.17).

use sk_core::privacy::MessageCleaner;
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use crate::error::CmdError;
use crate::journal::JournalDto;
use crate::state::AppState;

/// The records of the Journal without personal data. If it is not known who the user is, there
/// is nothing to clean them with, and the page gets none.
///
/// Its own failure is not recorded: the page asks again after every change of the Journal.
#[tauri::command]
#[specta::specta]
pub async fn get_journal(state: State<'_, AppState>) -> Result<JournalDto, CmdError> {
    let env = state.env().await?;
    let view = state.journal_view();
    spawn_blocking(move || view.to_dto(&MessageCleaner::new(&env)))
        .await
        .map_err(|error| {
            tracing::error!(%error, "the Journal crashed");
            CmdError::new("scan_internal")
        })
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
