//! Commands about the program and the computer.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sk_core::env::{DriveInfo, KnownFolder};
use sk_core::model::{EnvironmentSnapshot, FindingId, Target};
use sk_core::version::AppInfo;
use specta::Type;
use tauri::async_runtime::spawn_blocking;
use tauri::State;

use crate::backup_result::BackupEnded;
use crate::error::CmdError;
use crate::explorer::Place;
use crate::jobs::JobId;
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

/// What the page may show in Explorer. It is a closed list: a path that did not come from the
/// program itself is refused (SPEC-11 §4.1, §4.8).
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
    /// The last backup, selected in its folder. Of another one nothing is known any more:
    /// `file_missing`, as if it was deleted.
    BackupOutput {
        /// The backup.
        job: JobId,
    },
    /// A file the last backup could not remove, selected in its folder: a copy without
    /// encryption or something temporary.
    BackupLeftover {
        /// The backup.
        job: JobId,
        /// As its result has it.
        path: String,
    },
    /// `report.html` of the last backup, if it is not inside an archive, in the browser.
    Report {
        /// The backup.
        job: JobId,
    },
    /// An unfinished backup from the last `estimate_backup`, selected in its folder. Any other
    /// path is refused with `unknown_partial`.
    StalePartial {
        /// As the estimate has it.
        path: String,
    },
    /// `LICENSE` next to the program.
    License,
    /// `THIRD_PARTY_LICENSES.html` next to the program, in the browser.
    ThirdPartyLicenses,
    /// A web page in the browser. A link without an address is refused with `unknown_link`.
    Link {
        /// Its name: the addresses are known only here.
        link: AppLink,
    },
}

/// Shows a file or a folder of the program, a finding or a known web page.
#[tauri::command]
#[specta::specta]
pub async fn open_path(state: State<'_, AppState>, target: OpenTarget) -> Result<(), CmdError> {
    let shown = async {
        let data = || state.data_dir.as_ref().map_err(CmdError::clone);
        let missing = || CmdError::new("file_missing");
        let next_to_program = |name: &str| {
            let dir = state.program_dir.as_ref().ok_or_else(missing)?;
            Ok::<_, CmdError>(dir.join(name))
        };
        let place = match target {
            OpenTarget::Finding { id } => Place::File(finding_path(&state, &id)?),
            OpenTarget::DataDir => Place::data(data()?),
            OpenTarget::LogFile => Place::logs(data()?),
            OpenTarget::ConfigFile => Place::config(data()?),
            OpenTarget::BackupOutput { job } => {
                let output = |ended: &BackupEnded| ended.output().map(Path::to_path_buf);
                Place::File(state.jobs.ended_backup(job, output).ok_or_else(missing)?)
            }
            OpenTarget::BackupLeftover { job, path } => {
                let left = |ended: &BackupEnded| ended.left(&path).map(Path::to_path_buf);
                Place::File(state.jobs.ended_backup(job, left).ok_or_else(missing)?)
            }
            OpenTarget::Report { job } => {
                let report = state.jobs.ended_backup(job, BackupEnded::report);
                Place::Document(report.ok_or_else(missing)?)
            }
            OpenTarget::StalePartial { path } => {
                let known = state.leftovers.find(&path);
                Place::File(known.ok_or_else(|| CmdError::new("unknown_partial"))?)
            }
            OpenTarget::License => Place::Text(next_to_program("LICENSE")?),
            OpenTarget::ThirdPartyLicenses => {
                Place::Document(next_to_program("THIRD_PARTY_LICENSES.html")?)
            }
            OpenTarget::Link { link } => {
                let address = link.address();
                Place::Page(address.ok_or_else(|| CmdError::new("unknown_link"))?)
            }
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
            Ok(false) => Err(missing()),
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
