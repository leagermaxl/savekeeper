//! Export phase of a backup (SPEC-10 §4.3, step 1): runs the selected
//! `Target::SystemExport` findings and writes their files into the container as
//! `system/<exporter_id>/…`.
//!
//! Every exporter writes into its own temporary folder ([`staging`]); then the files
//! are copied into the container ([`pack`]). The folders stay until the phase ends,
//! because `programs` and `checklist` read the files of earlier exports. An export
//! with an elevated task runs only through the [`ElevationBroker`]. A failed export is
//! recorded and the phase goes on (principle P7); only cancellation and a failed write
//! to the container stop it.

mod facts;
mod pack;
mod runner;
mod staging;

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use sk_core::env::Environment;
use sk_core::events::{BackupPhase, EventSink};
use sk_core::model::{Finding, FindingId, ScanIssue, Target};
use sk_core::path::to_extended;
use sk_core::template::PathTemplate;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask, ElevationBroker, ElevationError};
use sk_core::CancellationToken;
use sk_system::{ExportError, ExportResult};

use crate::files::{
    by_importance, path_template, without_user_name, ExportWarning, FilesError, FilesState,
    Progress,
};
use crate::registry;
use crate::sink::ArchiveSink;
use crate::source::OpenError;
use crate::{ErrorCode, ExportStatus, ManifestError, ManifestExport, RetryPolicy};

pub use runner::ExportRunner;
pub(crate) use staging::real_path;
use staging::Staging;

/// The exporter that runs last and gets its `params` from the selected findings.
const CHECKLIST: &str = "checklist";

/// Warning of an exporter: a file is only in the cloud and was not opened (FR-10-15).
const ISSUE_CLOUD_ONLY: &str = "issue.system.cloud_only";

/// Warning of an exporter about a registry key that is not saved completely (SPEC-06 §4.5).
const ISSUE_REGISTRY_INCOMPLETE: &str = "issue.system.registry_incomplete";

/// The export phase and what it works with.
pub(crate) struct ExportPhase<'a> {
    /// For path templates and to keep names out of messages.
    pub env: &'a Environment,
    /// The exporters.
    pub exporters: &'a dyn ExportRunner,
    /// Runs the exports that need administrator rights.
    pub elevation: &'a dyn ElevationBroker,
    /// Existing folder for temporary files, owned by the caller. The phase creates one
    /// new folder there and removes it at the end. For exports with administrator
    /// rights it must be on a local disk and be, or lie in, the data folder or a
    /// `*.partial` folder (SPEC-14 §4.5.3), whatever the target of the backup is. Not
    /// every program takes a path over `MAX_PATH`: pass a short one.
    pub temp_dir: &'a Path,
    /// Retries of a temporary file that another program (an antivirus) holds.
    pub retry: &'a RetryPolicy,
    /// Messages of the elevated tasks.
    pub events: &'a EventSink,
    /// Cancellation of the backup.
    pub cancel: &'a CancellationToken,
    /// The container.
    pub sink: &'a mut dyn ArchiveSink,
    /// Progress of the backup.
    pub progress: &'a mut Progress,
    /// Result, shared with the other phases.
    pub state: &'a mut FilesState,
}

/// Why an export gave no result.
enum Failure {
    /// The backup is cancelled.
    Cancelled,
    /// Recorded; the backup goes on.
    Failed(ExportStatus, ErrorCode, String),
}

impl From<ExportError> for Failure {
    fn from(e: ExportError) -> Self {
        let (status, code) = match &e {
            ExportError::Cancelled => return Self::Cancelled,
            ExportError::NotAvailable => (ExportStatus::Unavailable, ErrorCode::ExportFailed),
            ExportError::NeedsElevation => {
                (ExportStatus::ElevationDenied, ErrorCode::ElevationDenied)
            }
            ExportError::Timeout | ExportError::ProcessFailed { .. } | ExportError::Io(_) => {
                (ExportStatus::Failed, ErrorCode::ExportFailed)
            }
        };
        Self::Failed(status, code, e.to_string())
    }
}

impl From<ElevationError> for Failure {
    fn from(e: ElevationError) -> Self {
        let (status, code) = match &e {
            ElevationError::Cancelled => return Self::Cancelled,
            ElevationError::Denied | ElevationError::Unsupported => {
                (ExportStatus::ElevationDenied, ErrorCode::ElevationDenied)
            }
            ElevationError::HelperFailed { .. }
            | ElevationError::Timeout
            | ElevationError::Protocol(_) => (ExportStatus::Failed, ErrorCode::ExportFailed),
        };
        Self::Failed(status, code, e.to_string())
    }
}

impl ExportPhase<'_> {
    /// Runs the selected system exports of `findings` one after another, in the order
    /// of the exporter catalogue (SPEC-06 §4.3), `checklist` last.
    ///
    /// On an error the finding being exported is marked `interrupted`, and the ones
    /// after it are missing in [`FilesState::findings`] and [`FilesState::exports`].
    pub async fn run(
        &mut self,
        findings: &[Finding],
        selection: &BTreeSet<FindingId>,
    ) -> Result<(), FilesError> {
        let selected = in_order(findings, selection);
        if selected.is_empty() {
            return Ok(());
        }
        if self.cancel.is_cancelled() {
            return Err(FilesError::Cancelled);
        }
        self.progress.phase(BackupPhase::Exports);
        let staging = Staging::create(self.temp_dir).map_err(|e| e.to_string());
        // Exporters with files in the backup.
        let mut saved = HashSet::new();
        for (finding, exporter_id, params) in selected {
            if self.cancel.is_cancelled() {
                return Err(FilesError::Cancelled);
            }
            let id = &finding.id;
            self.state.outcome(id);
            let params = if exporter_id == CHECKLIST {
                let skipped = self
                    .state
                    .findings
                    .values()
                    .map(|o| o.cloud_only_files)
                    .sum();
                facts::checklist_params(findings, selection, skipped)
            } else {
                params.clone()
            };
            let mut export = ManifestExport {
                finding_id: id.clone(),
                exporter_id: exporter_id.to_owned(),
                params,
                files: Vec::new(),
                status: ExportStatus::Failed,
                elevated: false,
            };
            let out_dir = staging
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|s| s.folder(exporter_id).map_err(|e| e.to_string()));
            let result = match out_dir {
                Ok(out_dir) => {
                    let result = self.export(&mut export, &out_dir).await;
                    if !export.files.is_empty() {
                        saved.insert(exporter_id);
                    } else if !saved.contains(exporter_id) {
                        // Leftovers must not look like an export to the checklist.
                        staging::remove(&out_dir);
                    }
                    result
                }
                Err(e) => {
                    let message = format!("no temporary folder: {e}");
                    self.error(id, None, ErrorCode::Io, message);
                    Ok(())
                }
            };
            // Also after a stop: files already in the container must be listed.
            self.state.exports.push(export);
            if let Err(stop) = result {
                self.state.outcome(id).interrupted = true;
                return Err(stop);
            }
        }
        Ok(())
    }

    /// Runs one export and saves its files; `Err` if the phase must stop.
    async fn export(
        &mut self,
        export: &mut ManifestExport,
        out_dir: &Path,
    ) -> Result<(), FilesError> {
        // An export may take minutes before its first file.
        self.progress.part_done(0, &export.exporter_id);
        let id = export.finding_id.clone();
        let result = match self.produce(export, out_dir).await {
            Ok(result) => result,
            Err(Failure::Cancelled) => return Err(FilesError::Cancelled),
            Err(Failure::Failed(status, code, message)) => {
                export.status = status;
                // Nothing to save here, like a finding without files (§5).
                self.state.outcome(&id).empty = status == ExportStatus::Unavailable;
                self.error(&id, None, code, message);
                return Ok(());
            }
        };
        for issue in result.warnings {
            self.warning(&id, issue);
        }
        self.pack(export, out_dir, &result.files)?;
        if !export.files.is_empty() {
            export.status = ExportStatus::Complete;
            self.progress.file_done(0, &export.exporter_id);
        } else if self.state.outcome(&id).errors == 0 {
            export.status = ExportStatus::Unavailable;
            self.state.outcome(&id).empty = true;
            let message = "the export has no files".to_owned();
            self.error(&id, None, ErrorCode::ExportFailed, message);
        }
        Ok(())
    }

    /// Lets the exporter, or the elevation broker for it, write into `out_dir`.
    async fn produce(
        &mut self,
        export: &mut ManifestExport,
        out_dir: &Path,
    ) -> Result<ExportResult, Failure> {
        let (runner, id) = (self.exporters, export.exporter_id.as_str());
        match runner.elevated_task(id, out_dir) {
            None => Ok(runner.run(id, &export.params, out_dir, self.cancel).await?),
            Some(task) => {
                let outcome = self.elevate(task, out_dir, &mut export.elevated).await?;
                Ok(runner
                    .elevated_result(id, out_dir, outcome, self.cancel)
                    .await?)
            }
        }
    }

    /// Runs `task`; `elevated` tells whether it was started.
    async fn elevate(
        &mut self,
        task: ElevatedTask,
        out_dir: &Path,
        elevated: &mut bool,
    ) -> Result<ElevatedOutcome, Failure> {
        // The helper would refuse it, but only after the UAC prompt.
        if !staging::is_empty(out_dir).map_err(ExportError::Io)? {
            return Err(Failure::Failed(
                ExportStatus::Failed,
                ErrorCode::ExportFailed,
                "the export folder is not empty".to_owned(),
            ));
        }
        let result = self
            .elevation
            .run(task, self.events.clone(), self.cancel.clone())
            .await;
        *elevated = !matches!(
            result,
            Err(ElevationError::Denied | ElevationError::Unsupported | ElevationError::Cancelled)
        );
        Ok(result?)
    }

    /// Sorts a warning of an exporter: a skipped cloud-only file (FR-10-15) and an incomplete
    /// registry key are errors of the manifest, the rest is kept for the report and the log
    /// (§4.1).
    fn warning(&mut self, id: &FindingId, mut issue: ScanIssue) {
        if issue.message_key == ISSUE_CLOUD_ONLY {
            let path = issue.message_args.get("path").map(Path::new);
            // Attributes only, the file is not opened.
            let size = path
                .and_then(|p| std::fs::symlink_metadata(to_extended(p)).ok())
                .filter(std::fs::Metadata::is_file)
                .map_or(0, |meta| meta.len());
            let outcome = self.state.outcome(id);
            outcome.cloud_only_files += 1;
            outcome.cloud_only_bytes += size;
            let source = path.map(|p| path_template(p, self.env));
            let message = OpenError::CloudOnly.to_string();
            self.error(id, source, ErrorCode::CloudOnly, message);
            return;
        }
        if issue.message_key == ISSUE_REGISTRY_INCOMPLETE {
            let key = issue.message_args.get("key").map_or("", String::as_str);
            self.error(id, None, ErrorCode::Incomplete, registry::incomplete(key));
            return;
        }
        for (name, value) in &mut issue.message_args {
            if name == "path" {
                *value = path_template(Path::new(value.as_str()), self.env)
                    .as_str()
                    .to_owned();
            }
            *value = without_user_name(value, self.env);
        }
        self.state.export_warnings.push(ExportWarning {
            finding: id.clone(),
            issue,
        });
    }

    /// Records an error. Output of programs may name the user: the session cleans all
    /// messages before they are written.
    fn error(
        &mut self,
        id: &FindingId,
        source: Option<PathTemplate>,
        code: ErrorCode,
        message: String,
    ) {
        self.state.outcome(id).errors += 1;
        self.state.errors.push(ManifestError {
            finding_id: Some(id.clone()),
            source,
            code,
            message,
        });
    }
}

/// The selected exports with their exporter ids and params, in the order they run.
///
/// The catalogue order matters more than the importance: `programs` reads the file of
/// `winget`. Exports of the same exporter go by importance.
fn in_order<'f>(
    findings: &'f [Finding],
    selection: &BTreeSet<FindingId>,
) -> Vec<(&'f Finding, &'f str, &'f serde_json::Value)> {
    let catalogue: Vec<&str> = sk_system::registry().iter().map(|e| e.id()).collect();
    let rank = |id: &str| {
        let known = catalogue.iter().position(|known| *known == id);
        (id == CHECKLIST, known.unwrap_or(catalogue.len()))
    };
    let mut selected: Vec<_> = findings
        .iter()
        .filter(|f| selection.contains(&f.id))
        .filter_map(|f| match &f.target {
            Target::SystemExport {
                exporter_id,
                params,
            } => Some((f, exporter_id.as_str(), params)),
            _ => None,
        })
        .collect();
    selected.sort_by(|a, b| {
        rank(a.1)
            .cmp(&rank(b.1))
            .then_with(|| by_importance(a.0, b.0))
    });
    selected
}

#[cfg(test)]
mod facts_tests;
#[cfg(test)]
mod failure_tests;
#[cfg(test)]
mod test_util;
#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
mod win_tests;
