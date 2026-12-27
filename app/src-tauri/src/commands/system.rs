//! Commands about the program and the computer.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sk_core::env::{DriveInfo, KnownFolder};
use sk_core::model::{EnvironmentSnapshot, FindingId, Target};
use sk_core::version::AppInfo;
use specta::Type;
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use crate::error::CmdError;
use crate::explorer::Place;
use crate::links::AppLink;
use crate::state::{data_dir, AppState};

/// The answer of [`app_info`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AppInfoDto {
    /// Version, build and data folder.
    pub info: AppInfo,
    /// Addresses of the links the UI may show; a link without an address is missing.
    pub links: BTreeMap<AppLink, String>,
}

/// What the program is: version, build, data folder and links («About», SPEC-11 §4.19).
#[tauri::command]
#[specta::specta]
pub async fn app_info(state: State<'_, AppState>) -> Result<AppInfoDto, CmdError> {
    let info = async {
        Ok(AppInfoDto {
            info: AppInfo::new(&data_dir()?),
            links: AppLink::addresses(env!("CARGO_PKG_REPOSITORY")),
        })
    };
    state.command(info).await
}

/// The computer without personal data: the Journal puts the version of Windows into the text
/// for a bug report (SPEC-11 §4.17).
#[tauri::command]
#[specta::specta]
pub async fn get_environment(state: State<'_, AppState>) -> Result<EnvironmentSnapshot, CmdError> {
    let snapshot = async { Ok(EnvironmentSnapshot::from_env(&*state.env().await?)) };
    state.command(snapshot).await
}

/// The drives as they are now (SPEC-11 §4.1): the page asks again when the user comes back to
/// the window, an external disk may have been plugged in.
#[tauri::command]
#[specta::specta]
pub async fn list_drives() -> Result<Vec<DriveInfo>, CmdError> {
    let drives = spawn_blocking(sk_core::env::list_drives).await;
    Ok(drives.unwrap_or_else(|error| {
        tracing::error!(%error, "the list of drives crashed");
        Vec::new()
    }))
}

/// What the page may show in Explorer. It is a closed list: the page never sends a path
/// (SPEC-11 §4.1, §4.8).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpenTarget {
    /// The folder or the file of a finding in the open report, selected in its folder.
    Finding {
        /// The finding.
        id: FindingId,
    },
    /// `savekeeper-data`.
    DataDir,
    /// The folder with the logs.
    LogFile,
    /// The config file, selected in its folder.
    ConfigFile,
}

/// Shows a file or a folder of the program, or a finding, in Explorer.
#[tauri::command]
#[specta::specta]
pub async fn open_path(state: State<'_, AppState>, target: OpenTarget) -> Result<(), CmdError> {
    let shown = async {
        let data = state.data_dir.as_ref().map_err(CmdError::clone)?;
        let place = match target {
            OpenTarget::Finding { id } => Place::File(finding_path(&state, &id)?),
            OpenTarget::DataDir => Place::data(data),
            OpenTarget::LogFile => Place::logs(data),
            OpenTarget::ConfigFile => Place::config(data),
        };
        let explorer = Arc::clone(&state.explorer);
        // The logs are needed most when something is wrong: Explorer is found without it too.
        let env = state.env().await.ok();
        let shown = spawn_blocking(move || {
            let windows = env
                .as_ref()
                .and_then(|env| env.known_folder(KnownFolder::WinDir));
            let there = place.prepare()?;
            if there {
                explorer(windows, &place)?;
            }
            Ok(there)
        });
        match shown
            .await
            .unwrap_or_else(|error| Err(io::Error::other(error)))
        {
            Ok(true) => Ok(()),
            Ok(false) => Err(CmdError::new("file_missing")),
            Err(error) => Err(CmdError::new("open_failed").with_arg("error", error.to_string())),
        }
    };
    state.command(shown).await
}

/// Where the finding `id` of the open report is on this computer.
fn finding_path(state: &AppState, id: &FindingId) -> Result<PathBuf, CmdError> {
    let report = state.report().ok_or_else(|| CmdError::new("no_report"))?;
    let finding = report.findings.iter().find(|finding| finding.id == *id);
    match finding.map(|finding| &finding.target) {
        Some(Target::FileSet { resolved, .. } | Target::File { resolved, .. }) => {
            Ok(resolved.clone())
        }
        // The page has no button for them.
        Some(Target::Registry { .. } | Target::SystemExport { .. }) => {
            Err(CmdError::new("file_missing"))
        }
        None => Err(CmdError::new("unknown_finding")),
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
