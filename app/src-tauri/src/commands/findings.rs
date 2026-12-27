//! Commands that change the findings of the open report (SPEC-11 §4.1, §4.13).

use sk_core::model::{Category, FindingId, Target};
use sk_core::CancellationToken;
use tauri::{AppHandle, Runtime, State};

use crate::error::CmdError;
use crate::jobs::{self, JobId};
use crate::open_report::{remove_finding, EditError};
use crate::selection::SelectionTotals;
use crate::state::AppState;

/// Measures a folder of the user and puts it into the open report. What came of it is told by
/// `sk://user-finding`.
#[tauri::command]
#[specta::specta]
pub async fn add_user_finding<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    path: String,
) -> Result<JobId, CmdError> {
    state.command(jobs::folder::start(&app, &path)).await
}

/// Takes an unknown folder with everything nested in it out of the open report, and out of the
/// next scans. If the config must not be written (`config_read_only`), only the next scans are
/// not changed.
#[tauri::command]
#[specta::specta]
pub async fn ignore_unknown(
    state: State<'_, AppState>,
    id: FindingId,
) -> Result<SelectionTotals, CmdError> {
    state.command(ignore(&state, id)).await
}

async fn ignore(state: &AppState, id: FindingId) -> Result<SelectionTotals, CmdError> {
    let report = state.report().ok_or_else(|| CmdError::new("no_report"))?;
    let folder = report
        .findings
        .iter()
        .find(|finding| finding.id == id && finding.category == Category::Unknown)
        .and_then(|finding| match &finding.target {
            Target::FileSet { root, .. } => Some(root.as_str().to_owned()),
            _ => None,
        })
        // Also if it is gone: the page may be a moment behind.
        .ok_or_else(|| CmdError::new("not_unknown"))?;
    let remembered = state
        .change_config(|config| {
            let ignored = &mut config.scan.ignored_templates;
            let lower = folder.to_lowercase();
            if !ignored.iter().any(|line| line.to_lowercase() == lower) {
                ignored.push(folder);
            }
            Ok(())
        })
        .await;
    if let Err(error) = &remembered {
        // Otherwise the user can try again.
        if error.code != "config_read_only" {
            return Err(error.clone());
        }
    }
    let never = CancellationToken::new();
    let edited = state.edit_report(report.scan_id, &never, move |report, selection| {
        remove_finding(report, selection, &id);
        SelectionTotals::of(report, selection)
    });
    let totals = edited.await.map_err(|error| match error {
        // Another report was opened meanwhile.
        EditError::NotOpen => CmdError::new("no_report"),
        EditError::Cancelled | EditError::Crashed => CmdError::new("scan_internal"),
    })?;
    remembered.map(|()| totals)
}

#[cfg(test)]
#[path = "findings_tests.rs"]
mod tests;
