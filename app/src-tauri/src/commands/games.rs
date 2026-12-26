//! Commands about the game database (SPEC-11 §4.1, §4.16).

use serde::Serialize;
use sk_core::CancellationToken;
use sk_games::{ManifestSource, ManifestStore};
use specta::Type;
use tauri::{AppHandle, Runtime, State};
use time::OffsetDateTime;

use crate::error::CmdError;
use crate::jobs::{self, JobId};
use crate::state::AppState;

/// The game database the next scan would use without the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ManifestInfoDto {
    /// Number of games.
    pub games: u32,
    /// When the program last asked whether it is current; `None` for the built-in one.
    #[serde(with = "time::serde::rfc3339::option")]
    #[specta(type = Option<String>)]
    pub checked_at: Option<OffsetDateTime>,
    /// `YYYY-MM-DD` of the built-in one.
    pub embedded_date: Option<String>,
}

/// The game database as it is now. Nothing is asked over the network.
#[tauri::command]
#[specta::specta]
pub async fn get_manifest_info(state: State<'_, AppState>) -> Result<ManifestInfoDto, CmdError> {
    let info = async {
        let data = state.data_dir.clone()?;
        let store = ManifestStore::new(&state.config(), &data.root);
        let manifest = store.load(false, &CancellationToken::new()).await;
        let manifest = manifest.map_err(|error| {
            CmdError::new("manifest_unreadable").with_arg("error", error.to_string())
        })?;
        let embedded_date = match &manifest.meta.source {
            ManifestSource::Embedded { snapshot_date } => Some(snapshot_date.clone()),
            ManifestSource::Downloaded | ManifestSource::Cache => None,
        };
        Ok(ManifestInfoDto {
            games: u32::try_from(manifest.meta.games).unwrap_or(u32::MAX),
            checked_at: store.checked_at().filter(|_| embedded_date.is_none()),
            embedded_date,
        })
    };
    state.command(info).await
}

/// Starts an update of the game database. It ends with `sk://manifest-updated` and
/// `sk://job-finished`; `cancel_job` or a new scan stops it.
#[tauri::command]
#[specta::specta]
pub async fn update_manifest<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
) -> Result<JobId, CmdError> {
    state.command(async { jobs::manifest::start(&app) }).await
}

#[cfg(test)]
#[path = "games_tests.rs"]
mod tests;
