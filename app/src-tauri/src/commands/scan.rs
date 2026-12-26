//! Commands about scans and the start screen (SPEC-11 §4.1, §4.15).

use std::io;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sk_core::config::Config;
use sk_core::model::{CollectorToggles, LlmMode, ScanReport};
use sk_engine::{ScanOptions, ScanSummary};
use specta::Type;
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, Runtime, State};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::CmdError;
use crate::jobs::{self, JobId};
use crate::state::AppState;

/// What to scan. It is valid for one scan and does not get into the config (SPEC-11 §4.15).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
pub struct ScanOptionsDto {
    /// Drives where the files of the user are looked for. The one with Windows is searched in
    /// any case.
    pub drives: Vec<char>,
    /// What to look for.
    pub collectors: CollectorToggles,
    /// LLM mode.
    pub llm: LlmMode,
}

impl ScanOptionsDto {
    fn into_options(self, config: &Config) -> ScanOptions {
        ScanOptions {
            // The heuristics take them from the config as well; from here they get into the
            // report, as in the CLI.
            roots: config.scan.extra_roots.clone(),
            collectors: self.collectors,
            llm: self.llm,
            max_depth: None,
            drives: Some(self.drives),
        }
    }
}

/// A saved scan on the start screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ScanSummaryDto {
    /// For [`load_scan`].
    pub scan_id: Uuid,
    /// When it ended.
    #[serde(with = "time::serde::rfc3339")]
    #[specta(type = String)]
    pub finished_at: OffsetDateTime,
    /// Number of findings.
    pub findings: u32,
}

impl From<ScanSummary> for ScanSummaryDto {
    fn from(scan: ScanSummary) -> Self {
        Self {
            scan_id: scan.scan_id,
            finished_at: scan.finished_at,
            findings: scan.findings,
        }
    }
}

/// What the start screen says about the computer, the user and the settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct StartInfoDto {
    /// Computer name.
    pub machine_name: String,
    /// Whose profile is scanned. Only to be shown: it must not get into reports and logs.
    pub user_name: String,
    /// The program has administrator rights.
    pub is_elevated: bool,
    /// Number of folders in `scan.extra_roots`.
    pub extra_roots: u32,
    /// Why settings and reports will not stay next to the program.
    pub data_dir_warning: Option<DataDirWarning>,
}

/// What is wrong with the folder of the program (SPEC-11 §4.15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
#[expect(dead_code, reason = "detected by T-14-06")]
pub enum DataDirWarning {
    /// The program was started from inside a ZIP file.
    InsideZip,
    /// The folder is read-only.
    NotWritable,
}

/// Starts a scan. Until it succeeds the open report stays open.
#[tauri::command]
#[specta::specta]
pub async fn start_scan<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    opts: ScanOptionsDto,
) -> Result<JobId, CmdError> {
    let CollectorToggles {
        rules,
        games,
        system,
        heuristics,
    } = opts.collectors;
    if !(rules || games || system || heuristics) {
        return Err(CmdError::new("nothing_to_scan"));
    }
    jobs::scan::start(&app, opts.into_options(&state.config()))
}

/// The open report, or a saved one of this user, which does not become the open one.
#[tauri::command]
#[specta::specta]
pub async fn get_report(
    state: State<'_, AppState>,
    scan_id: Option<Uuid>,
) -> Result<Arc<ScanReport>, CmdError> {
    match (state.report(), scan_id) {
        (Some(open), None) => Ok(open),
        (None, None) => Err(CmdError::new("no_report")),
        (Some(open), Some(id)) if open.scan_id == id => Ok(open),
        (_, Some(id)) => read_scan(&state, id).await.map(Arc::new),
    }
}

/// Saved scans of this user on this computer, newest first. None if it is not known who the
/// user is.
#[tauri::command]
#[specta::specta]
pub async fn list_recent_scans(
    state: State<'_, AppState>,
) -> Result<Vec<ScanSummaryDto>, CmdError> {
    let Ok(data) = &state.data_dir else {
        return Ok(Vec::new());
    };
    let Some(owner) = state.owner().await else {
        return Ok(Vec::new());
    };
    let dir = data.scans();
    let scans = spawn_blocking(move || sk_engine::list_scans(&dir, &owner)).await;
    let scans = scans.unwrap_or_else(|error| {
        tracing::error!(%error, "the list of scans crashed");
        Vec::new()
    });
    Ok(scans.into_iter().map(ScanSummaryDto::from).collect())
}

/// Opens a saved scan with the selection of the user. If it is open already, it stays as it
/// is: its selection may be newer than the file.
#[tauri::command]
#[specta::specta]
pub async fn load_scan(state: State<'_, AppState>, scan_id: Uuid) -> Result<(), CmdError> {
    // Otherwise the slower of two clicks on one scan could bring back the selection it has read
    // before the user changed it.
    let _one_at_a_time = state.loading.lock().await;
    if state.report().is_some_and(|open| open.scan_id == scan_id) {
        state.jobs.forget_failed_scan();
        return Ok(());
    }
    let report = read_scan(&state, scan_id).await?;
    let files = state.selection_files.clone();
    let (report, selection) = spawn_blocking(move || {
        let selection = files.read(&report);
        (report, selection)
    })
    .await
    .map_err(|error| unreadable(scan_id, &io::Error::other(error)))?;
    state.open_report(report, selection);
    Ok(())
}

/// What the start screen needs to know.
#[tauri::command]
#[specta::specta]
pub async fn get_start_info(state: State<'_, AppState>) -> Result<StartInfoDto, CmdError> {
    let env = state.env().await?;
    let extra_roots = state.config().scan.extra_roots.len();
    Ok(StartInfoDto {
        machine_name: env.machine_name.clone(),
        user_name: env.user_name.clone(),
        is_elevated: env.is_elevated,
        extra_roots: u32::try_from(extra_roots).unwrap_or(u32::MAX),
        data_dir_warning: None,
    })
}

/// A saved report of this user. The file name comes from a [`Uuid`], so it cannot lead out of
/// the folder.
async fn read_scan(state: &AppState, id: Uuid) -> Result<ScanReport, CmdError> {
    let unknown = || CmdError::new("unknown_scan");
    let dir = state.data_dir.as_ref().map_err(|_| unknown())?.scans();
    let owner = state.owner().await.ok_or_else(unknown)?;
    spawn_blocking(move || sk_engine::read_scan(&dir, &owner, id))
        .await
        .unwrap_or_else(|error| Err(io::Error::other(error)))
        .map_err(|error| unreadable(id, &error))?
        .ok_or_else(unknown)
}

/// The scan is there but cannot be opened. The reason goes only to the log.
fn unreadable(id: Uuid, error: &io::Error) -> CmdError {
    tracing::warn!(scan = %id, %error, "a saved scan cannot be opened");
    CmdError::new("scan_unreadable")
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
