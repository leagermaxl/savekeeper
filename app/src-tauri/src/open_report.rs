//! Changes the user makes to the open report: a folder of their own and «Ignore»
//! (SPEC-11 §4.1, §4.13).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io;
use std::sync::{Arc, PoisonError};

use sk_core::model::{Finding, FindingId, IssueSeverity, ScanIssue, ScanReport, Target};
use sk_core::privacy::redact;
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;
use tauri::async_runtime::spawn_blocking;
use uuid::Uuid;

use crate::state::AppState;

/// The message of a report that is not in its file.
const SAVE_FAILED: &str = "report.save_failed";

/// Why the open report has not been changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// It was cancelled in time.
    Cancelled,
    /// The report is not open any more.
    NotOpen,
    /// The change has crashed; the reason is in the log.
    Crashed,
}

impl AppState {
    /// Changes the report `scan` and its selection together, and then writes the report. The
    /// selection gets into its file a moment later, as always.
    ///
    /// `edit` may read the disk, so it works on a copy without any lock. If the user changes
    /// the selection meanwhile, it is called again with the new one: no tick is lost, and what
    /// `edit` decides is about what is selected now.
    ///
    /// If the report cannot be written, the change stays until the program ends, and the
    /// Journal says so, as after a scan.
    pub async fn edit_report<T: Send + 'static>(
        &self,
        scan: Uuid,
        cancel: &CancellationToken,
        edit: impl Fn(&mut ScanReport, &mut BTreeSet<FindingId>) -> T + Send + Sync + 'static,
    ) -> Result<T, EditError> {
        // One change at a time, and no saved scan is read before the file has the change.
        let _one_at_a_time = self.loading.lock().await;
        let edit = Arc::new(edit);
        loop {
            let (old, old_selection) = self.report_and_selection(scan)?;
            let copy = (Arc::clone(&old), old_selection.clone(), Arc::clone(&edit));
            let edited = spawn_blocking(move || {
                let (report, mut selection, edit) = copy;
                let mut report = ScanReport::clone(&report);
                let result = edit(&mut report, &mut selection);
                (report, selection, result)
            });
            let edited = tokio::select! {
                () = cancel.cancelled() => return Err(EditError::Cancelled),
                edited = edited => edited,
            };
            let (mut report, selection, result) = edited.map_err(|error| {
                tracing::error!(%error, "a change of the report crashed");
                EditError::Crashed
            })?;
            if cancel.is_cancelled() {
                return Err(EditError::Cancelled);
            }
            let changed = report != *old;
            if changed {
                // Now there is another attempt to write it.
                report
                    .issues
                    .retain(|issue| issue.message_key != SAVE_FAILED);
            }
            let report = changed.then(|| Arc::new(report));
            if !self.replace(&old, &old_selection, report.clone(), selection) {
                continue;
            }
            if let Some(report) = report {
                self.write_changed(report).await;
            }
            return Ok(result);
        }
    }

    /// The report `scan` with its selection, if it is the open one.
    fn report_and_selection(
        &self,
        scan: Uuid,
    ) -> Result<(Arc<ScanReport>, BTreeSet<FindingId>), EditError> {
        // The guard stays: until the end the selection belongs to this report.
        let report = self
            .current_report
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let open = report.as_ref().filter(|open| open.scan_id == scan);
        let open = open.ok_or(EditError::NotOpen)?;
        let selection = self
            .selection
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        Ok((Arc::clone(open), selection.clone()))
    }

    /// Puts the changed report and selection in place of the old ones. `false` and no change
    /// if the old ones are not there any more. `report` is `None` if it is the same.
    fn replace(
        &self,
        old: &Arc<ScanReport>,
        old_selection: &BTreeSet<FindingId>,
        report: Option<Arc<ScanReport>>,
        selection: BTreeSet<FindingId>,
    ) -> bool {
        let mut current = self
            .current_report
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let is_open = current.as_ref().is_some_and(|open| Arc::ptr_eq(open, old));
        let mut current_selection = self
            .selection
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if !is_open || *current_selection != *old_selection {
            return false;
        }
        if selection != *old_selection {
            self.selection_files.changed(old.scan_id, selection.clone());
            *current_selection = selection;
        }
        if report.is_some() {
            *current = report;
            self.journal.report_changed();
        }
        true
    }

    /// Writes the changed report. After a failure its messages say that it is not saved.
    async fn write_changed(&self, report: Arc<ScanReport>) {
        let Ok(data) = &self.data_dir else { return };
        let (dir, written) = (data.scans(), Arc::clone(&report));
        let saved = spawn_blocking(move || sk_engine::save_changed_scan(&dir, &written)).await;
        let Err(error) = saved.unwrap_or_else(|error| Err(io::Error::other(error))) else {
            return;
        };
        tracing::warn!(%error, "the changed report is not saved");
        let error = error.to_string();
        let error = match self.env().await {
            Ok(env) => redact(&error, &env),
            Err(_) => error,
        };
        let issue = ScanIssue {
            severity: IssueSeverity::Error,
            source: "engine".to_owned(),
            path: None,
            message_key: SAVE_FAILED.to_owned(),
            message_args: BTreeMap::from([("error".to_owned(), error)]),
        };
        let mut current = self
            .current_report
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(open) = current.as_mut().filter(|open| Arc::ptr_eq(open, &report)) {
            Arc::make_mut(open).issues.push(issue);
            self.journal.report_changed();
        }
    }
}

/// Takes the finding `id` with everything nested in it out of the report and the selection.
pub fn remove_finding(
    report: &mut ScanReport,
    selection: &mut BTreeSet<FindingId>,
    id: &FindingId,
) {
    let removed = with_nested(&report.findings, id);
    let folders: HashSet<PathTemplate> = report
        .findings
        .iter()
        .filter(|finding| removed.contains(&finding.id))
        .filter_map(|finding| match &finding.target {
            Target::FileSet { root, .. } => Some(root.clone()),
            _ => None,
        })
        .collect();
    report
        .unknown_summaries
        .retain(|summary| !folders.contains(&summary.path));
    report
        .findings
        .retain(|finding| !removed.contains(&finding.id));
    for finding in &mut report.findings {
        finding.children.retain(|child| !removed.contains(child));
    }
    selection.retain(|id| !removed.contains(id));
    report.totals = sk_score::totals(&report.findings, |finding| finding.default_selected);
}

/// `id` and the findings below it at any depth.
fn with_nested(findings: &[Finding], id: &FindingId) -> HashSet<FindingId> {
    let mut found = HashSet::new();
    let mut open = vec![id];
    while let Some(id) = open.pop() {
        // A saved report may hold anything, even a circle.
        if found.insert(id.clone()) {
            let finding = findings.iter().find(|finding| finding.id == *id);
            open.extend(finding.into_iter().flat_map(|finding| &finding.children));
        }
    }
    found
}

#[cfg(test)]
#[path = "open_report_tests.rs"]
mod tests;
