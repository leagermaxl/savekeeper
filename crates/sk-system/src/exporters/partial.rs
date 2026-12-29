//! Exports made of several independent parts (one `.reg` file per key, JSON files,
//! copied files): a failed part is a warning, the export fails only when no part
//! succeeded.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sk_core::model::{RegHive, ScanIssue};

use super::warning;
use crate::error::ExportError;
use crate::exporter::{ExportResult, ExportedFile, RestoreHint};
use crate::reg_export::{full_key, ExportedBranch};

/// Warning: a registry key to export does not exist (SPEC-06 §4.5). Args: `key`.
pub(crate) const ISSUE_KEY_MISSING: &str = "issue.system.registry_key_missing";

/// Warning: `reg export` of a key failed. Args: `key`, `error`.
pub(crate) const ISSUE_EXPORT_FAILED: &str = "issue.system.registry_export_failed";

/// Warning: a registry key is saved, but some of its values or subkeys are not in the file
/// (SPEC-06 §4.5, T-06-18). Args: `key`.
pub(crate) const ISSUE_INCOMPLETE: &str = "issue.system.registry_incomplete";

/// Warning: the values of a registry key cannot be read. Args: `key`, `error`.
pub(crate) const ISSUE_READ_FAILED: &str = "issue.system.registry_read_failed";

/// Warning: a file could not be copied into the backup. Args: `path`, `error`.
pub(crate) const ISSUE_FILE_COPY_FAILED: &str = "issue.system.file_copy_failed";

/// Warning: a folder could not be listed. Args: `path`, `error`.
pub(crate) const ISSUE_FOLDER_READ_FAILED: &str = "issue.system.folder_read_failed";

/// Warning: a file is only in the cloud and was not opened, so it is not in the backup
/// (SPEC-10 FR-10-15). Args: `path`.
pub(crate) const ISSUE_CLOUD_ONLY: &str = "issue.system.cloud_only";

/// Warnings of the failed parts and the first error.
#[derive(Debug, Default)]
pub(crate) struct Partial {
    warnings: Vec<ScanIssue>,
    first_error: Option<ExportError>,
    /// Files skipped because they are only in the cloud (each warned once).
    cloud_only: BTreeSet<PathBuf>,
}

impl Partial {
    /// Records a failed part about `hive\key`: a missing key
    /// ([`ExportError::NotAvailable`]) gives [`ISSUE_KEY_MISSING`], any other error
    /// `failed_key` with the error text. Cancellation is returned to stop the export.
    pub(crate) fn add(
        &mut self,
        hive: RegHive,
        key: &str,
        failed_key: &str,
        err: ExportError,
    ) -> Result<(), ExportError> {
        let mut args = BTreeMap::from([("key".to_owned(), full_key(hive, key))]);
        let issue = match &err {
            ExportError::Cancelled => return Err(err),
            ExportError::NotAvailable => ISSUE_KEY_MISSING,
            _ => {
                args.insert("error".to_owned(), err.to_string());
                failed_key
            }
        };
        self.add_issue(issue, args, err)
    }

    /// Records a failed part as the warning `message_key` with `message_args` (the
    /// caller adds the error text if the key needs it). Cancellation is returned to stop
    /// the export.
    pub(crate) fn add_issue(
        &mut self,
        message_key: &str,
        message_args: BTreeMap<String, String>,
        err: ExportError,
    ) -> Result<(), ExportError> {
        if matches!(err, ExportError::Cancelled) {
            return Err(err);
        }
        tracing::debug!(issue = message_key, error = %err, "export part failed");
        self.warnings.push(warning(message_key, message_args));
        self.first_error.get_or_insert(err);
        Ok(())
    }

    /// Records a failed part about the file or folder `path` as the warning
    /// `message_key` with the arguments `path` and `error`. Cancellation is returned to
    /// stop the export.
    pub(crate) fn add_path(
        &mut self,
        message_key: &str,
        path: &Path,
        err: ExportError,
    ) -> Result<(), ExportError> {
        let args = BTreeMap::from([
            ("path".to_owned(), path.to_string_lossy().into_owned()),
            ("error".to_owned(), err.to_string()),
        ]);
        self.add_issue(message_key, args, err)
    }

    /// Takes the file of the exported `hive\key`; the warning [`ISSUE_INCOMPLETE`] if something
    /// is not in it.
    pub(crate) fn branch(
        &mut self,
        hive: RegHive,
        key: &str,
        branch: ExportedBranch,
    ) -> ExportedFile {
        if !branch.is_whole {
            let args = BTreeMap::from([("key".to_owned(), full_key(hive, key))]);
            self.note(warning(ISSUE_INCOMPLETE, args));
        }
        branch.file
    }

    /// Records a non-fatal issue that is not a failed part (an `Info` note, a skipped
    /// item): it never becomes the error of the export.
    pub(crate) fn note(&mut self, issue: ScanIssue) {
        self.warnings.push(issue);
    }

    /// Records the file `path` that is only in the cloud and was not opened (SPEC-10
    /// FR-10-15): the warning [`ISSUE_CLOUD_ONLY`] with the argument `path`, once per
    /// path. It is not a failed part.
    pub(crate) fn cloud_only(&mut self, path: &Path) {
        if self.cloud_only.insert(path.to_path_buf()) {
            tracing::debug!(path = %path.display(), "cloud-only file not opened");
            let args = BTreeMap::from([("path".to_owned(), path.to_string_lossy().into_owned())]);
            self.warnings.push(warning(ISSUE_CLOUD_ONLY, args));
        }
    }

    /// The result with `files` and the warnings. With no file at all: the first error;
    /// else, when cloud-only files were skipped, a result without files whose warnings
    /// say so; else [`ExportError::NotAvailable`] (nothing to export).
    pub(crate) fn finish(
        self,
        files: Vec<ExportedFile>,
        restore_hint: RestoreHint,
    ) -> Result<ExportResult, ExportError> {
        if files.is_empty() {
            if let Some(err) = self.first_error {
                return Err(err);
            }
            if self.cloud_only.is_empty() {
                return Err(ExportError::NotAvailable);
            }
        }
        Ok(ExportResult {
            files,
            warnings: self.warnings,
            restore_hint,
        })
    }
}
