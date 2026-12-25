//! The end of a backup that is verified (FR-10-09, SPEC-10 §4.3, T-10-11).
//!
//! 1. The container is finished without `manifest.json` and flushed to the disk.
//! 2. It is opened again and every file in it is compared with the journal.
//! 3. The manifest, which now can tell the result, is added as the last file. Of a `zip`
//!    only the directory is written again, after the manifest: the archive is not touched
//!    before the place where the directory began.
//! 4. The manifest is read back, and the directory compared with the one of step 2.
//!
//! So whatever happens in between, no manifest says that a verification was done which
//! was not. The final name comes after step 4.

use sk_core::events::BackupPhase;
use sk_core::CancellationToken;

use super::end::{write_error, MANIFEST};
use super::{closed, BackupSession};
use crate::files::FilesError;
use crate::sink::{Layout, SinkError};
use crate::verify::{check_manifest, verify, Job, Outcome, VerifyError, DIRECTORY};
use crate::{
    BackupManifest, BackupStatus, ErrorCode, ManifestError, Verification, VerificationMismatch,
};

impl BackupSession {
    /// Verifies the container and completes it. A backup with mismatches is no error: its
    /// manifest has the status `verify_failed`.
    pub(super) fn complete_verified(
        &mut self,
        status: BackupStatus,
        cancel: &CancellationToken,
    ) -> Result<BackupManifest, FilesError> {
        let before = self.seal()?;
        if cancel.is_cancelled() {
            return Err(FilesError::Cancelled);
        }
        self.progress.phase(BackupPhase::Verify);
        let mut outcome = self.read_back(before, cancel)?;
        let status = if outcome.foreign.is_empty() {
            status
        } else {
            BackupStatus::CompleteWithIssues
        };
        self.report_foreign(&mut outcome);
        if !outcome.verification.ok {
            return Ok(self.verify_failed(outcome));
        }
        let verification = outcome.verification;
        let checked_files = verification.checked_files;
        #[cfg(test)]
        if let Some(hook) = self.before_manifest.take() {
            hook();
        }
        let sink = self.sink.as_mut().ok_or_else(closed)?;
        match sink.reopen() {
            // It was damaged after it was read back.
            Err(SinkError::Damaged) => {
                return Ok(self.verify_failed(one_mismatch(
                    checked_files,
                    VerificationMismatch {
                        archive_path: DIRECTORY.to_owned(),
                        expected_blake3: None,
                        actual_blake3: None,
                    },
                )));
            }
            result => result.map_err(write_error)?,
        }
        let (mut manifest, written) = self.write_manifest(status, verification, cancel)?;
        self.manifest_written();
        let layouts = before.zip(self.seal()?);
        let wrong = check_manifest(
            self.partial.path(),
            layouts,
            MANIFEST,
            &written,
            &manifest,
            &self.request.options.retry_locked,
        )
        .map_err(FilesError::Unreadable)?;
        if let Some(mismatch) = wrong {
            return Ok(self.verify_failed(one_mismatch(checked_files, mismatch)));
        }
        manifest.totals.archive_bytes = self.close()?;
        self.remove_journal();
        Ok(manifest)
    }

    /// Finishes the container, which can be continued after that; returns the directory of
    /// a `zip`.
    fn seal(&mut self) -> Result<Option<Layout>, FilesError> {
        let sink = self.sink.as_mut().ok_or_else(closed)?;
        sink.seal().map_err(write_error)?;
        Ok(sink.layout())
    }

    /// Compares the container with the journal and the state.
    fn read_back(
        &mut self,
        layout: Option<Layout>,
        cancel: &CancellationToken,
    ) -> Result<Outcome, FilesError> {
        let log = self.log.as_mut().ok_or_else(closed)?;
        // While the manifest is added, this is the only list of what is saved.
        log.persist().map_err(FilesError::Target)?;
        let totals = self.state.totals();
        let exports = self.state.exports.iter().flat_map(|export| &export.files);
        let journal = self.names.journal(self.number);
        let journal = journal.file_name().unwrap_or_default().to_string_lossy();
        let job = Job {
            container: self.partial.path(),
            layout,
            ignored: &[&journal],
            files: exports.chain(self.state.registry.values()).collect(),
            service_files: &self.service_files,
            journal: log.read_back().map_err(FilesError::EntryLog)?,
            lines: log.written(),
            progress: self.progress.again(totals.bytes, totals.files),
            retry: &self.request.options.retry_locked,
            cancel,
        };
        verify(job).map_err(|e| match e {
            VerifyError::Cancelled => FilesError::Cancelled,
            VerifyError::Unreadable(e) => FilesError::Unreadable(e),
            VerifyError::EntryLog(e) => FilesError::EntryLog(e),
        })
    }

    /// Records the files that others put into the folder; they stay there.
    fn report_foreign(&mut self, outcome: &mut Outcome) {
        for path in std::mem::take(&mut outcome.foreign) {
            self.io_error(format!(
                "a file in the folder of the backup is not a part of it: {path}"
            ));
        }
        if outcome.foreign_not_listed > 0 {
            self.io_error(format!(
                "{} more files in the folder of the backup are not a part of it",
                outcome.foreign_not_listed
            ));
        }
    }

    fn io_error(&mut self, message: String) {
        self.state.errors.push(ManifestError {
            finding_id: None,
            source: None,
            code: ErrorCode::Io,
            message,
        });
    }

    /// Completes the container with a manifest that says what is wrong, as far as that is
    /// possible: one with a damaged directory is left as it is, with the journal.
    fn verify_failed(&mut self, outcome: Outcome) -> BackupManifest {
        // It is too late to cancel, and such a backup is not encrypted.
        self.start_finish();
        if outcome.not_listed > 0 {
            self.io_error(format!(
                "the verification found {} more differences that are not listed",
                outcome.not_listed
            ));
        }
        let status = BackupStatus::VerifyFailed;
        let size = self.sink.as_ref().map_or(0, |sink| sink.size());
        let manifest = self.manifest(status, outcome.verification.clone(), size);
        let written = self.retract_manifest().and_then(|()| {
            self.write_manifest(status, outcome.verification, &CancellationToken::new())
        });
        // Also without the manifest: a closed zip can be opened.
        match (written, self.close()) {
            (Ok((mut manifest, _)), Ok(size)) => {
                manifest.totals.archive_bytes = size;
                self.remove_journal();
                manifest
            }
            _ => manifest,
        }
    }
}

/// Everything was as written when it was read back, but `mismatch` was found after that.
fn one_mismatch(checked_files: u64, mismatch: VerificationMismatch) -> Outcome {
    Outcome {
        verification: Verification {
            performed: true,
            ok: false,
            checked_files,
            mismatches: vec![mismatch],
        },
        ..Outcome::default()
    }
}
