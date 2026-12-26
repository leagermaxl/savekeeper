//! The selection of the user: what is recommended, how much is selected, and its file
//! (SPEC-11 §4.1, §4.3).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use sk_backup::counted_findings;
use sk_core::model::{Category, FindingId, ScanReport, Sensitivity};
use specta::Type;
use tauri::async_runtime;
use uuid::Uuid;

/// A selection is written when it has not changed for this long.
const DELAY: Duration = Duration::from_millis(500);

/// The findings of `report` that the program recommends.
pub fn recommended(report: &ScanReport) -> BTreeSet<FindingId> {
    report
        .findings
        .iter()
        .filter(|finding| finding.default_selected)
        .map(|finding| finding.id.clone())
        .collect()
}

/// How much is selected in the whole report. Counted like the size of the backup
/// (SPEC-10 §4.6): a `nested` finding is a part of its parent if that is selected too.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Type)]
pub struct SelectionTotals {
    /// Selected findings.
    pub selected_count: u32,
    /// Their size.
    pub selected_bytes: u64,
    /// Those with keys, passwords and the like.
    pub sensitive_selected: u32,
    /// Those that are not saved without administrator rights; 0 if the scan had them.
    pub elevation_needed: u32,
}

impl SelectionTotals {
    /// The totals of `selection` in `report`.
    pub fn of(report: &ScanReport, selection: &BTreeSet<FindingId>) -> Self {
        let elevated = report.environment.is_elevated;
        let mut totals = Self::default();
        for (finding, bytes) in counted_findings(report, selection) {
            let sensitive = finding.sensitivity == Sensitivity::High
                || finding.category == Category::Credentials;
            let needs_rights = finding.requires_elevation && !elevated;
            // The number of findings fits: a report has no 4 billion of them.
            totals.selected_count += 1;
            totals.selected_bytes = totals.selected_bytes.saturating_add(bytes);
            totals.sensitive_selected += u32::from(sensitive);
            totals.elevation_needed += u32::from(needs_rights);
        }
        totals
    }
}

/// The files `scans/<scan_id>.selection.json`.
///
/// A change is written in the background once there was no other for [`DELAY`]. Until it is in
/// the file it is kept here under the id of its scan, so opening another report neither loses
/// it nor mixes the two up.
#[derive(Clone)]
pub struct SelectionFiles(Arc<Files>);

struct Files {
    /// `DataDir::scans`; without it nothing is saved.
    dir: Option<PathBuf>,
    /// The newest selections that are not in their files yet.
    unsaved: Mutex<HashMap<Uuid, Arc<BTreeSet<FindingId>>>>,
    /// Held during a write, so that an older selection never lands on a newer one. No command
    /// takes it.
    writing: Mutex<()>,
}

impl SelectionFiles {
    /// The files in `dir`.
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self(Arc::new(Files {
            dir,
            unsaved: Mutex::default(),
            writing: Mutex::default(),
        }))
    }

    /// The selection of `scan` is now `selection`.
    pub fn changed(&self, scan: Uuid, selection: BTreeSet<FindingId>) {
        if self.0.dir.is_none() {
            return;
        }
        let selection = self.0.keep(scan, selection);
        let files = Arc::clone(&self.0);
        async_runtime::spawn(async move {
            tokio::time::sleep(DELAY).await;
            // After a later change its own task writes.
            if files.is_newest(scan, &selection) {
                async_runtime::spawn_blocking(move || files.write(scan));
            }
        });
    }

    /// The selection to open `report` with: the last one of the user or, if there is none that
    /// can be read, the recommended one. Reads a file.
    pub fn read(&self, report: &ScanReport) -> BTreeSet<FindingId> {
        let unsaved = self.0.unsaved().get(&report.scan_id).cloned();
        let selection = unsaved
            .map(|selection| BTreeSet::clone(&selection))
            .or_else(|| self.0.read(report.scan_id));
        let Some(mut selection) = selection else {
            return recommended(report);
        };
        let known: HashSet<_> = report.findings.iter().map(|finding| &finding.id).collect();
        selection.retain(|id| known.contains(id));
        selection
    }

    /// Writes everything that is not in its file yet, now. For the end of the program.
    pub fn write_all(&self) {
        let scans: Vec<Uuid> = self.0.unsaved().keys().copied().collect();
        for scan in scans {
            self.0.write(scan);
        }
    }
}

impl Files {
    /// Remembers the newest selection of `scan` until it is written.
    fn keep(&self, scan: Uuid, selection: BTreeSet<FindingId>) -> Arc<BTreeSet<FindingId>> {
        let selection = Arc::new(selection);
        self.unsaved().insert(scan, Arc::clone(&selection));
        selection
    }

    fn read(&self, scan: Uuid) -> Option<BTreeSet<FindingId>> {
        sk_engine::read_selection(self.dir.as_deref()?, scan).unwrap_or_else(|error| {
            tracing::warn!(%scan, %error, "the saved selection cannot be read");
            None
        })
    }

    /// Writes the newest selection of `scan`, if it is not in the file yet. After a failure it
    /// stays here: the next change or the end of the program tries again.
    fn write(&self, scan: Uuid) {
        let Some(dir) = &self.dir else { return };
        let _one_at_a_time = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(selection) = self.unsaved().get(&scan).cloned() else {
            return;
        };
        if let Err(error) = sk_engine::save_selection(dir, scan, &selection) {
            tracing::warn!(%scan, %error, "the selection is not saved");
            return;
        }
        // Only now: whoever opens the scan during the write must not read the old file.
        let mut unsaved = self.unsaved();
        if is_same(unsaved.get(&scan), &selection) {
            unsaved.remove(&scan);
        }
    }

    fn is_newest(&self, scan: Uuid, selection: &Arc<BTreeSet<FindingId>>) -> bool {
        is_same(self.unsaved().get(&scan), selection)
    }

    /// Never held during a write.
    fn unsaved(&self) -> MutexGuard<'_, HashMap<Uuid, Arc<BTreeSet<FindingId>>>> {
        self.unsaved.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether `newest` is the very change `selection`, not only an equal one.
fn is_same(
    newest: Option<&Arc<BTreeSet<FindingId>>>,
    selection: &Arc<BTreeSet<FindingId>>,
) -> bool {
    newest.is_some_and(|newest| Arc::ptr_eq(newest, selection))
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
