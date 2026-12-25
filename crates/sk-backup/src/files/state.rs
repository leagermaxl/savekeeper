//! Result of the write phases, kept in the backup session until `finalize`:
//! enough to retry the locked files and to build the manifest (SPEC-10 §4.1, §4.4).

use std::collections::BTreeMap;
use std::path::PathBuf;

use sk_core::model::{FindingId, ScanIssue};
use sk_core::template::PathTemplate;

use crate::archive_path::ArchivePath;
use crate::{
    ExportFile, FindingStatus, LockedEntry, LockedProcess, ManifestError, ManifestExport,
    ManifestFindingStats, ManifestTotals,
};

/// Changed files listed in [`FilesState::changed`]; the manifest has all of them.
pub(crate) const MAX_CHANGED: usize = 500;

/// A source file to copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileJob {
    /// Finding the file is saved in.
    pub finding: FindingId,
    /// Absolute path on this machine; never goes into the manifest.
    pub path: PathBuf,
    /// The path as a template.
    pub source: PathTemplate,
    /// Where it goes.
    pub archive: ArchivePath,
    /// Size when it was listed.
    pub size: u64,
}

/// A file that stayed locked through all retries (FR-10-06); `job` is all a
/// later retry needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LockedFile {
    /// The file.
    pub job: FileJob,
    /// Processes that held it; empty if they are unknown.
    pub processes: Vec<LockedProcess>,
}

impl LockedFile {
    /// The `locked[]` item of the manifest.
    pub fn to_manifest(&self) -> LockedEntry {
        LockedEntry {
            finding_id: self.job.finding.clone(),
            source: self.job.source.clone(),
            processes: self.processes.clone(),
        }
    }
}

/// A warning of a system export that is not an error of the manifest; for the
/// report and `logs/backup.log` (§4.1). Paths in it are templates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExportWarning {
    /// Finding of the export.
    pub finding: FindingId,
    /// The warning.
    pub issue: ScanIssue,
}

/// What happened to one finding.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FindingOutcome {
    /// Files written.
    pub files: u64,
    /// Their bytes.
    pub bytes: u64,
    /// Some of its files are saved in more specific findings (§4.2).
    pub saved_elsewhere: bool,
    /// Files in `FilesState::locked`.
    pub locked: u64,
    /// Items in `FilesState::errors`.
    pub errors: u64,
    /// Cloud-only files among `errors` (FR-10-15) ...
    pub cloud_only_files: u64,
    /// ... and their size.
    pub cloud_only_bytes: u64,
    /// The finding has no files at all (§5).
    pub empty: bool,
    /// The phase was cancelled or stopped while the finding was written.
    pub interrupted: bool,
}

impl FindingOutcome {
    /// Status of the finding in the manifest.
    pub fn status(&self) -> FindingStatus {
        let saved = self.files > 0 || self.saved_elsewhere;
        // Cloud-only files alone make the finding partial (FR-10-15).
        let only_cloud = self.locked == 0 && self.errors == self.cloud_only_files;
        if self.empty {
            FindingStatus::Skipped
        } else if self.locked == 0 && self.errors == 0 && !self.interrupted {
            FindingStatus::Complete
        } else if saved || (only_cloud && !self.interrupted) {
            FindingStatus::Partial
        } else {
            FindingStatus::Failed
        }
    }

    /// `ManifestFinding.stats`.
    pub fn stats(&self) -> ManifestFindingStats {
        ManifestFindingStats {
            total_bytes: self.bytes,
            file_count: self.files,
        }
    }
}

/// State of the write phases (the export and registry phases add their findings to
/// the same one). The entries of files are in `entries.jsonl`.
#[derive(Debug, Clone, Default)]
pub(crate) struct FilesState {
    /// Outcomes of the findings that were started; a finding the phase did not
    /// reach (cancelled) is missing.
    pub findings: BTreeMap<FindingId, FindingOutcome>,
    /// Locked files.
    pub locked: Vec<LockedFile>,
    /// `registry/<id>.reg` of the registry findings that are saved
    /// (`archive_path`, `size` and `blake3` of `ManifestFinding`).
    pub registry: BTreeMap<FindingId, ExportFile>,
    /// System exports that were started, in that order, for `exports[]`.
    pub exports: Vec<ManifestExport>,
    /// Warnings of the exports.
    pub export_warnings: Vec<ExportWarning>,
    /// Errors, for `errors[]`.
    pub errors: Vec<ManifestError>,
    /// Files that changed while they were copied (`EntryFlag::ChangedDuringRead`), for the
    /// report: the first [`MAX_CHANGED`] of them ...
    pub changed: Vec<(FindingId, PathTemplate)>,
    /// ... and the number of all.
    pub changed_files: u64,
}

impl FilesState {
    /// The outcome of `id`, created on first use.
    pub fn outcome(&mut self, id: &FindingId) -> &mut FindingOutcome {
        self.findings.entry(id.clone()).or_default()
    }

    /// Notes that a saved file changed while it was copied.
    pub fn add_changed(&mut self, id: &FindingId, source: &PathTemplate) {
        self.changed_files += 1;
        if self.changed.len() < MAX_CHANGED {
            self.changed.push((id.clone(), source.clone()));
        }
    }

    /// Totals of the phase; `archive_bytes` is known only at the end.
    pub fn totals(&self) -> ManifestTotals {
        let sum = |field: fn(&FindingOutcome) -> u64| self.findings.values().map(field).sum();
        ManifestTotals {
            files: sum(|o| o.files),
            bytes: sum(|o| o.bytes),
            archive_bytes: 0,
            locked: self.locked.len() as u64,
            errors: self.errors.len() as u64,
        }
    }
}
