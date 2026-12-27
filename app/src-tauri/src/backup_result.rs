//! How a backup ended, for the summary screen (SPEC-11 §4.1, §4.14).

use std::error::Error as _;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sk_backup::{
    BackupError, BackupFormat, BackupManifest, BackupResult, BackupStatus, ErrorCode, ExportStatus,
    FindingStatus, ManifestFinding, ManifestTarget,
};
use sk_core::model::FindingId;
use sk_core::template::PathTemplate;
use specta::Type;

use crate::error::CmdError;

/// Items of `not_saved` that the page gets.
const MAX_NOT_SAVED: usize = 100;

/// `report.html` of a backup in a folder. The one of a ZIP is inside the archive.
const REPORT: &str = "report.html";

/// How a backup ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BackupOutcome {
    /// Everything selected is saved.
    Complete,
    /// Some files are not saved.
    WithIssues,
    /// What was written differs from what was read.
    VerifyFailed,
    /// The backup is there, but not encrypted.
    NotEncrypted,
    /// The backup is there, but under its temporary name.
    NotRenamed,
    /// The user stopped it.
    Cancelled,
    /// There is no backup that could be relied on.
    Failed,
}

/// The result of a backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct BackupResultDto {
    /// How it ended.
    pub outcome: BackupOutcome,
    /// Why; only for `Failed`, `NotEncrypted` and `NotRenamed`.
    pub error: Option<CmdError>,
    /// The backup, or the `.partial` that was kept.
    pub path: Option<String>,
    /// A copy without encryption that is still on the drive (FR-11-19).
    pub unencrypted_copy: Option<String>,
    /// Temporary files that could not be removed. There may be Wi-Fi keys in them.
    pub leftovers: Vec<String>,
    /// `report.html` is a file that can be opened: not inside an archive.
    pub has_report: bool,
    /// It is or was to be an archive: the report with the whole list of `not_saved` is inside.
    pub archive: bool,
    /// The finished backup was read back and is right.
    pub verified: bool,
    /// It can only be opened with the password.
    pub encrypted: bool,
    /// Findings that are saved, some of them maybe not completely.
    pub findings: u32,
    /// Bytes read from the sources.
    pub bytes: u64,
    /// What is not saved, at most 100 items.
    pub not_saved: Vec<NotSavedDto>,
    /// How many there are.
    pub not_saved_total: u32,
    /// There is no copy of the drivers in the backup.
    pub drivers_missing: bool,
}

/// A finding that is not saved, or not completely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct NotSavedDto {
    /// `None` if it is about the whole backup.
    pub finding: Option<FindingId>,
    /// Title of the finding. Without one the path as a template, or nothing.
    pub title: String,
    /// The reason; the most frequent one if there are several.
    pub code: ErrorCode,
    /// Files that are not saved; 0 if nobody knows how many: the reason is not about files, or
    /// the whole folder could not be read.
    pub files: u64,
    /// Some of `files` may be folders with everything in them.
    pub maybe_folders: bool,
}

/// The result with the paths, which the page only knows as texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupEnded {
    /// For the page.
    pub dto: BackupResultDto,
    output: Option<PathBuf>,
    /// The copy without encryption and the temporary files.
    left: Vec<PathBuf>,
}

impl BackupEnded {
    /// The backup has written its container to the end.
    pub fn finished(result: BackupResult) -> Self {
        let BackupResult {
            output_path,
            unencrypted_copy,
            manifest,
            status,
        } = result;
        let outcome = match status {
            BackupStatus::Complete => BackupOutcome::Complete,
            BackupStatus::CompleteWithIssues => BackupOutcome::WithIssues,
            // Only a kept `.partial` is incomplete: it cannot be relied on either.
            BackupStatus::VerifyFailed | BackupStatus::Incomplete => BackupOutcome::VerifyFailed,
        };
        let verification = &manifest.verification;
        let verified = verification.performed && verification.ok;
        let mut ended = Self::new(outcome, None, Some(output_path))
            .with_unencrypted(unencrypted_copy)
            .with_manifest(&manifest);
        ended.dto.verified = verified;
        ended.dto.encrypted = manifest.container.encrypted;
        ended
    }

    /// Tells what is in the backup and what is not. Not that it is verified or encrypted: only
    /// a finished backup is.
    fn with_manifest(mut self, manifest: &BackupManifest) -> Self {
        let output = self.output.as_ref();
        let archive = manifest.container.format == BackupFormat::Zip;
        let has_report = !archive
            && self.dto.outcome != BackupOutcome::VerifyFailed
            && output.is_some_and(|output| output.join(REPORT).is_file());
        let (not_saved, not_saved_total) = not_saved(manifest);
        let saved = manifest.findings.iter().filter(|finding| {
            matches!(
                finding.status,
                FindingStatus::Complete | FindingStatus::Partial
            )
        });
        self.dto = BackupResultDto {
            has_report,
            archive,
            findings: number(saved.count()),
            bytes: manifest.totals.bytes,
            not_saved,
            not_saved_total,
            drivers_missing: !manifest.exports.iter().any(|export| {
                export.exporter_id == "drivers" && export.status == ExportStatus::Complete
            }),
            ..self.dto
        };
        self
    }

    /// The backup has ended with an error. `target` is the folder it was written to.
    pub fn stopped(error: BackupError, target: &Path) -> Self {
        // The text may have paths: it goes only to the log, which is anonymized.
        if error.is_cancelled() {
            tracing::info!(%error, "the backup was stopped");
        } else {
            tracing::error!(%error, "the backup failed");
        }
        Self::from_error(error, target)
    }

    /// The backup crashed, or there is nothing to tell but `error`; `None` after a cancellation.
    pub fn without_result(error: Option<CmdError>) -> Self {
        let outcome = match error {
            Some(_) => BackupOutcome::Failed,
            None => BackupOutcome::Cancelled,
        };
        Self::new(outcome, error, None)
    }

    /// Adds the temporary files that are still there.
    pub fn with_leftovers(mut self, paths: Vec<PathBuf>) -> Self {
        let texts = paths.iter().map(|path| shown(path));
        self.dto.leftovers.extend(texts);
        self.left.extend(paths);
        self
    }

    /// The `.partial` has been removed.
    pub fn without_output(mut self) -> Self {
        self.dto.path = None;
        self.output = None;
        self
    }

    /// The backup itself, if there is one.
    pub fn output(&self) -> Option<&Path> {
        self.output.as_deref()
    }

    /// The file that is still on the drive and that the page calls `name`. `None` if there is
    /// no such one, or if two look the same to the page.
    pub fn left(&self, name: &str) -> Option<&Path> {
        let mut same = self.left.iter().filter(|path| shown(path) == name);
        same.next()
            .filter(|_| same.next().is_none())
            .map(PathBuf::as_path)
    }

    /// `report.html`, if it is a file.
    pub fn report(&self) -> Option<PathBuf> {
        let output = self.output.as_ref().filter(|_| self.dto.has_report)?;
        Some(output.join(REPORT))
    }

    fn new(outcome: BackupOutcome, error: Option<CmdError>, output: Option<PathBuf>) -> Self {
        Self {
            dto: BackupResultDto {
                error,
                path: output.as_deref().map(shown),
                ..empty(outcome)
            },
            output,
            left: Vec::new(),
        }
    }

    fn with_unencrypted(mut self, copy: Option<PathBuf>) -> Self {
        self.dto.unencrypted_copy = copy.as_deref().map(shown);
        self.left.extend(copy);
        self
    }

    fn from_error(error: BackupError, target: &Path) -> Self {
        let because = cause(&error);
        let failed = |error: CmdError, partial: Option<PathBuf>| {
            Self::new(BackupOutcome::Failed, Some(error), partial)
        };
        // Windows has many codes for a drive that is gone; what counts is whether it is there.
        let lost = || match target.try_exists() {
            Ok(true) => CmdError::new("backup_write_failed").with_arg("error", &*because),
            _ => CmdError::new("backup_drive_gone"),
        };
        match error {
            BackupError::Cancelled { partial } => {
                Self::new(BackupOutcome::Cancelled, None, partial)
            }
            BackupError::Cleanup { paths, cause, .. } => match cause {
                Some(cause) => Self::from_error(*cause, target),
                None => Self::without_result(None),
            }
            .with_leftovers(paths),
            BackupError::NotEncrypted {
                partial, manifest, ..
            } => {
                let error = CmdError::new("backup_not_encrypted").with_arg("error", because);
                Self::new(
                    BackupOutcome::NotEncrypted,
                    Some(error),
                    Some(partial.clone()),
                )
                .with_unencrypted(Some(partial))
                .with_manifest(&manifest)
            }
            BackupError::Rename {
                partial,
                unencrypted_copy,
                manifest,
                ..
            } => {
                let error = CmdError::new("backup_not_renamed").with_arg("error", because);
                Self::new(BackupOutcome::NotRenamed, Some(error), Some(partial))
                    .with_unencrypted(unencrypted_copy)
                    .with_manifest(&manifest)
            }
            BackupError::DiskFull {
                required_bytes,
                partial,
                ..
            } => {
                let error = CmdError::new("backup_disk_full");
                failed(
                    error.with_arg("required", required_bytes.to_string()),
                    partial,
                )
            }
            BackupError::TargetLost { partial, .. } => failed(lost(), partial),
            BackupError::Target { .. } => failed(lost(), None),
            BackupError::Unverified { partial, .. } => {
                let error = CmdError::new("backup_unverified").with_arg("error", because);
                failed(error, Some(partial))
            }
            BackupError::EntryLog { partial } => {
                failed(CmdError::new("backup_list_damaged"), Some(partial))
            }
            // The place has changed since `start_backup` looked at it.
            BackupError::Blocked { .. } => failed(CmdError::new("backup_blocked"), None),
            BackupError::PassphraseTooShort { .. } => {
                failed(CmdError::new("passphrase_required"), None)
            }
            _ => failed(CmdError::new("scan_internal"), None),
        }
    }
}

/// What the system says, without the paths: the page shows them itself.
pub fn cause(error: &BackupError) -> String {
    error
        .source()
        .map_or_else(|| error.to_string(), ToString::to_string)
}

fn empty(outcome: BackupOutcome) -> BackupResultDto {
    BackupResultDto {
        outcome,
        error: None,
        path: None,
        unencrypted_copy: None,
        leftovers: Vec::new(),
        has_report: false,
        archive: false,
        verified: false,
        encrypted: false,
        findings: 0,
        bytes: 0,
        not_saved: Vec::new(),
        not_saved_total: 0,
        drivers_missing: true,
    }
}

/// What a finding has lost.
#[derive(Default)]
struct Losses {
    /// How often every reason came, in the order of the first ones.
    codes: Vec<(ErrorCode, u64)>,
    files: u64,
    /// An error may stand for a whole folder, a locked file cannot.
    maybe_folders: bool,
    /// Paths of the errors.
    sources: Vec<PathTemplate>,
}

impl Losses {
    fn add_error(&mut self, code: ErrorCode, source: Option<&PathTemplate>) {
        if let Some(source) = source {
            self.files += 1;
            self.maybe_folders = true;
            self.sources.push(source.clone());
        }
        self.add(code);
    }

    fn add_locked(&mut self) {
        self.files += 1;
        self.add(ErrorCode::Locked);
    }

    fn add(&mut self, code: ErrorCode) {
        match self.codes.iter_mut().find(|(known, _)| *known == code) {
            Some((_, times)) => *times += 1,
            None => self.codes.push((code, 1)),
        }
    }

    /// The most frequent reason, the first of equal ones.
    fn code(&self) -> Option<ErrorCode> {
        let most = self.codes.iter().rev().max_by_key(|(_, times)| *times);
        most.map(|(code, _)| *code)
    }

    /// The number of files, if it says how much of `finding` is lost: not if it had none, or if
    /// its whole folder could not be read.
    fn files_of(&self, finding: &ManifestFinding) -> u64 {
        let is_whole = |root: &PathTemplate| self.sources.contains(root);
        match &finding.target {
            _ if finding.status == FindingStatus::Skipped => 0,
            ManifestTarget::FileSet { root, .. } if is_whole(root) => 0,
            _ => self.files,
        }
    }
}

/// The findings with files that are not saved, in the order of the report, then what belongs to
/// no finding; and the number of all of them.
fn not_saved(manifest: &BackupManifest) -> (Vec<NotSavedDto>, u32) {
    let mut by_finding = std::collections::BTreeMap::<&FindingId, Losses>::new();
    for locked in &manifest.locked {
        let losses = by_finding.entry(&locked.finding_id).or_default();
        losses.add_locked();
    }
    let mut common = Vec::new();
    for error in &manifest.errors {
        let source = error.source.as_ref();
        match &error.finding_id {
            Some(id) => {
                let losses = by_finding.entry(id).or_default();
                losses.add_error(error.code, source);
            }
            None => common.push(NotSavedDto {
                finding: None,
                title: source.map_or_else(String::new, |source| source.as_str().to_owned()),
                code: error.code,
                files: 0,
                maybe_folders: false,
            }),
        }
    }
    let of_findings = manifest.findings.iter().filter_map(|finding| {
        let losses = by_finding.get(&finding.id)?;
        let files = losses.files_of(finding);
        Some(NotSavedDto {
            finding: Some(finding.id.clone()),
            title: finding.title.clone(),
            code: losses.code()?,
            files,
            maybe_folders: files > 0 && losses.maybe_folders,
        })
    });
    let mut all: Vec<_> = of_findings.chain(common).collect();
    let total = number(all.len());
    all.truncate(MAX_NOT_SAVED);
    (all, total)
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn number(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[path = "backup_result_tests.rs"]
pub mod tests;
