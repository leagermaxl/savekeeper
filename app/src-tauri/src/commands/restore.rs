//! Commands of the restore screen (SPEC-13 §4.7).
//!
//! The backup is untrusted: the page names findings and programs by their ids. The only paths it
//! sends are the ones the user has picked or `find_backups` has found.

use std::sync::Arc;

use sk_backup::Passphrase;
use sk_core::model::FindingId;
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, Runtime, State};

use crate::error::CmdError;
use crate::folders;
use crate::jobs::{restore_open as open_job, restore_programs, JobId, JobKind};
use crate::restore::dto::{ConflictDto, FoundBackupDto, RestoreStateDto};
use crate::restore::errors::crashed;
use crate::restore::options::RestoreOptionsDto;
use crate::restore::plan_dto::RestorePlanDto;
use crate::restore::planning;
use crate::state::AppState;

/// Longest page of conflicts.
const MAX_CONFLICTS: u32 = 500;

/// Backups in the roots of the drives and in the folders there, newest first. A drive that is
/// slow to answer takes up to half a minute.
#[tauri::command]
#[specta::specta]
pub async fn find_backups(state: State<'_, AppState>) -> Result<Vec<FoundBackupDto>, CmdError> {
    state
        .command(async {
            let find = Arc::clone(&state.restore_tools.find_backups);
            let found = spawn_blocking(move || find()).await.map_err(crashed)?;
            Ok(found.into_iter().map(Into::into).collect())
        })
        .await
}

/// Opens a backup; the one that is open is closed. The job ends with `sk://restore-opened`, or
/// with an error in `sk://job-finished`.
#[tauri::command]
#[specta::specta]
pub async fn restore_open<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    path: String,
    passphrase: Option<String>,
) -> Result<JobId, CmdError> {
    // First of all: from here on it is never printed and is wiped after use.
    let passphrase = passphrase.filter(|it| !it.is_empty()).map(Passphrase::from);
    state
        .command(async {
            // `folder_unreadable` is about something else.
            let path =
                folders::absolute(&path).map_err(|_| CmdError::new("restore_backup_missing"))?;
            open_job::start(&app, path, passphrase)
        })
        .await
}

/// What a restore with `options` would do; nothing is changed. Answers `cancelled` if a newer
/// call has come, an installation has begun or the backup was closed.
#[tauri::command]
#[specta::specta]
pub async fn restore_plan(
    state: State<'_, AppState>,
    options: RestoreOptionsDto,
) -> Result<RestorePlanDto, CmdError> {
    state.command(planning::plan(&state, options)).await
}

/// Files of the finding `id` that have something in their place, by the last plan: different ones
/// first, then identical ones. At most 500; fewer than `limit` or 500 mean the end.
#[tauri::command]
#[specta::specta]
pub async fn restore_conflicts(
    state: State<'_, AppState>,
    id: FindingId,
    offset: u32,
    limit: u32,
) -> Result<Vec<ConflictDto>, CmdError> {
    state
        .command(async {
            let planned = state.restore.shown_plan()?;
            let conflicts = spawn_blocking(move || {
                let has = |finding: &sk_restore::PlannedFinding| finding.id == id;
                let plans = [&planned.selected, &planned.all];
                let plan = (plans.into_iter()).find(|it| it.plan.findings.iter().any(has))?;
                let all = plan.plan.plan_conflicts(plan.backup(), &id);
                let page = all
                    .skip(offset as usize)
                    .take(limit.min(MAX_CONFLICTS) as usize);
                Some(page.map(ConflictDto::from).collect::<Vec<_>>())
            });
            let conflicts = conflicts.await.map_err(crashed)?;
            conflicts.ok_or_else(|| CmdError::new("unknown_finding"))
        })
        .await
}

/// Installs programs of the last plan with winget. The user has agreed to it: winget accepts the
/// licenses. `cancel_job` ends the running installer; what is installed stays.
#[tauri::command]
#[specta::specta]
pub async fn restore_install_programs<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    ids: Vec<String>,
) -> Result<JobId, CmdError> {
    let started = async { restore_programs::start(&app, ids) };
    state.command(started).await
}

/// Where the restore is, for a page that was reloaded; `None` if no backup is open.
#[tauri::command]
#[specta::specta]
pub async fn get_restore_state(
    state: State<'_, AppState>,
) -> Result<Option<RestoreStateDto>, CmdError> {
    Ok(state.restore.state())
}

/// Closes the backup and stops its opening and its plan. Without an open backup nothing
/// happens. Answers `busy` while programs are being installed.
#[tauri::command]
#[specta::specta]
pub async fn restore_close(state: State<'_, AppState>) -> Result<(), CmdError> {
    let closed = async {
        if state.jobs.running(JobKind::RestorePrograms).is_some() {
            return Err(CmdError::new("busy"));
        }
        if let Some(job) = state.jobs.running(JobKind::RestoreOpen) {
            state.jobs.cancel(job);
        }
        state.restore.close();
        Ok(())
    };
    state.command(closed).await
}

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;
