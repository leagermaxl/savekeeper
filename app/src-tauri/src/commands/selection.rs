//! Commands about the selection in the open report (SPEC-11 §4.1).

use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use sk_core::model::FindingId;
use specta::Type;
use tauri::State;
use uuid::Uuid;

use crate::error::CmdError;
use crate::selection::{recommended, SelectionTotals};
use crate::state::AppState;

/// A finding the user has selected or left out.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
pub struct SelectionChange {
    /// The finding.
    pub id: FindingId,
    /// Whether it is selected now.
    pub selected: bool,
}

/// The answer of [`get_selection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct SelectionDto {
    /// The scan it belongs to: another one may have been opened since [`get_report`].
    ///
    /// [`get_report`]: super::scan::get_report
    pub scan_id: Uuid,
    /// The selected findings.
    pub selected: BTreeSet<FindingId>,
    /// How much that is.
    pub totals: SelectionTotals,
    /// It is not what the program recommends: before a new scan the user is asked
    /// (SPEC-11 §4.17).
    pub changed: bool,
}

/// The selection in the open report. The page needs it after a scan, after opening a saved one
/// and after a reload; without an open report it gets `no_report`.
#[tauri::command]
#[specta::specta]
pub async fn get_selection(state: State<'_, AppState>) -> Result<SelectionDto, CmdError> {
    state
        .command(async {
            state.with_selection(|report, selection| SelectionDto {
                scan_id: report.scan_id,
                selected: selection.clone(),
                totals: SelectionTotals::of(report, selection),
                changed: *selection != recommended(report),
            })
        })
        .await
}

/// Applies `changes` in their order. Ids that the open report does not have are ignored, as in
/// the backup (SPEC-10 §4.6): the page may be a moment behind.
#[tauri::command]
#[specta::specta]
pub async fn update_selection(
    state: State<'_, AppState>,
    changes: Vec<SelectionChange>,
) -> Result<SelectionTotals, CmdError> {
    state
        .command(async {
            state.change_selection(|report, selection| {
                let known: HashSet<_> = report.findings.iter().map(|finding| &finding.id).collect();
                for SelectionChange { id, selected } in changes {
                    if !selected {
                        selection.remove(&id);
                    } else if known.contains(&id) {
                        selection.insert(id);
                    }
                }
            })
        })
        .await
}

/// Selects what the program recommends, and nothing else.
#[tauri::command]
#[specta::specta]
pub async fn reset_selection(state: State<'_, AppState>) -> Result<SelectionTotals, CmdError> {
    state
        .command(async {
            state.change_selection(|report, selection| *selection = recommended(report))
        })
        .await
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
