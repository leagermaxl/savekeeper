//! Commands about running jobs.

use std::time::Instant;

use tauri::State;

use crate::error::CmdError;
use crate::jobs::JobId;
use crate::progress::ScanProgressDto;
use crate::state::AppState;

/// Asks a job to stop. It ends with `sk://job-finished`, usually with the outcome
/// `cancelled`. A job that has already ended needs nothing: that is not an error.
#[tauri::command]
#[specta::specta]
pub async fn cancel_job(state: State<'_, AppState>, job: JobId) -> Result<(), CmdError> {
    state.jobs.cancel(job);
    Ok(())
}

/// The scan screen: the running scan, or the last one if it failed. `None` in all other
/// cases. A page that has just loaded builds the screen from it (SPEC-11 §4.18).
#[tauri::command]
#[specta::specta]
pub async fn get_scan_progress(
    state: State<'_, AppState>,
) -> Result<Option<ScanProgressDto>, CmdError> {
    Ok(state.jobs.scan_progress(Instant::now()))
}
