//! The end of a session: a finished backup under its final name, or a stop
//! (FR-10-07, FR-10-08, SPEC-10 §5).

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use sk_core::config::BackupFormat;
use sk_core::events::BackupPhase;
use sk_core::fs::rename_new;
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;
use time::OffsetDateTime;

use super::names::exists;
use super::owned::PAUSES_MS;
use super::{closed, manifest_file, BackupContext, BackupSession};
use crate::files::FilesError;
use crate::sink::{SinkEntry, SinkError};
use crate::source::{Hashed, HashingReader};
use crate::{
    BackupError, BackupManifest, BackupResult, BackupStatus, ErrorCode, ManifestContainer,
    ManifestError, Verification,
};

/// The last file of a backup (§4.2).
pub(super) const MANIFEST: &str = "manifest.json";

impl BackupSession {
    /// See [`finalize`](super::finalize).
    pub(super) fn finish(mut self, ctx: &BackupContext) -> Result<BackupResult, BackupError> {
        let keep = self.request.options.keep_partial_on_cancel;
        let manifest = match self.complete(ctx) {
            Ok(manifest) => manifest,
            Err(stop) => return Err(self.stop(stop, keep)),
        };
        if manifest.status == BackupStatus::VerifyFailed {
            self.partial.keep();
            let output_path = self.partial.path().to_path_buf();
            let encryption = &self.request.options.encryption;
            return Ok(BackupResult {
                unencrypted_copy: encryption.is_some().then(|| output_path.clone()),
                output_path,
                status: manifest.status,
                manifest,
            });
        }
        if let Some(passphrase) = self.request.options.encryption.take() {
            return self.finish_encrypted(manifest, passphrase, ctx);
        }
        let output_path = match self.rename(self.partial.path()) {
            Ok((path, _)) => path,
            Err(source) => {
                // A complete backup is not thrown away for its name.
                self.partial.keep();
                return Err(BackupError::Rename {
                    partial: self.partial.path().to_path_buf(),
                    unencrypted_copy: None,
                    manifest: Box::new(manifest),
                    source,
                });
            }
        };
        self.partial.keep(); // Nothing has this name any more.
        Ok(BackupResult {
            output_path,
            unencrypted_copy: None,
            status: manifest.status,
            manifest,
        })
    }

    /// Writes the rest of the container and closes it. After an error the container is
    /// not complete; once it is, nothing here may fail.
    fn complete(&mut self, ctx: &BackupContext) -> Result<BackupManifest, FilesError> {
        let cancel = &ctx.cancel;
        if let Some(e) = self.broken.take() {
            return Err(FilesError::Target(e));
        }
        if cancel.is_cancelled() {
            return Err(FilesError::Cancelled);
        }
        self.completing = true;
        self.partial.keep();
        self.journal.keep();
        if let Err(e) = self.remove_temp() {
            self.report_temp(&e);
        }

        let status = if self.state.locked.is_empty() && self.state.errors.is_empty() {
            BackupStatus::Complete
        } else {
            BackupStatus::CompleteWithIssues
        };
        self.write_service_files(status, ctx)?;
        if self.request.options.verify {
            return self.complete_verified(status, cancel);
        }
        let (mut manifest, _) = self.write_manifest(status, Verification::default(), cancel)?;
        self.manifest_written();
        // Also puts it on the disk: that must be done before it gets the final name.
        manifest.totals.archive_bytes = self.close()?;
        self.remove_journal();
        Ok(manifest)
    }

    /// The manifest of a finished backup is in the container: only its encryption can still
    /// be cancelled.
    pub(super) fn manifest_written(&mut self) {
        if self.request.options.encryption.is_none() {
            self.start_finish();
        }
    }

    /// Reports the last phase, once. Call it right after the last look at the cancellation:
    /// from here on nothing may ask for it.
    pub(super) fn start_finish(&mut self) {
        if !std::mem::replace(&mut self.finishing, true) {
            self.progress.phase(BackupPhase::Finish);
        }
    }

    /// Ends the backup without a result; the error tells why and what is left.
    pub(super) fn stop(mut self, stop: FilesError, keep: bool) -> BackupError {
        let mut left = Vec::new();
        left.extend(self.leave_temp());
        let damaged = matches!(stop, FilesError::EntryLog(_));
        // All files are written: they are not thrown away for an error.
        let complete = self.completing && !matches!(stop, FilesError::Cancelled);
        let partial = if keep || damaged || complete {
            self.partial.keep();
            self.journal.keep();
            // A damaged journal stays: it may tell more than the manifest made of it.
            if self.write_incomplete(&stop).is_ok() && !damaged && !complete {
                self.remove_journal();
            }
            Some(self.partial.path().to_path_buf())
        } else {
            // Open files cannot be removed.
            self.sink = None;
            self.log = None;
            // That of a `dir` backup is in its folder.
            let journal = match self.request.options.format {
                BackupFormat::Zip => self.journal.remove(),
                BackupFormat::Dir => Ok(()),
            };
            let partial = self.partial.path().to_path_buf();
            match journal {
                Ok(()) => left.extend(self.partial.remove().err().map(|e| (partial, e))),
                // Only the archive leads to the journal (`stale_partials`), so it stays too.
                Err(e) => {
                    self.partial.keep();
                    left.push((partial, copy_of(&e)));
                    left.push((self.journal.path().to_path_buf(), e));
                }
            }
            None
        };
        with_left(self.error(stop, partial), left)
    }

    /// Removes the temporary folder for the last time; if that fails, it is left for the
    /// caller to report.
    pub(super) fn leave_temp(&mut self) -> Option<(PathBuf, io::Error)> {
        let e = self.remove_temp().err()?;
        self.report_temp(&e);
        let temp = self.temp.as_mut()?;
        temp.keep(); // Not again on drop.
        Some((temp.path().to_path_buf(), e))
    }

    /// The error for the caller.
    pub(super) fn error(&self, stop: FilesError, partial: Option<PathBuf>) -> BackupError {
        match stop {
            FilesError::Cancelled => BackupError::Cancelled { partial },
            FilesError::Target(source)
                if matches!(
                    source.kind(),
                    ErrorKind::StorageFull | ErrorKind::QuotaExceeded
                ) =>
            {
                BackupError::DiskFull {
                    required_bytes: self.required_bytes,
                    partial,
                    source,
                }
            }
            FilesError::Target(source) => BackupError::TargetLost { partial, source },
            FilesError::EntryLog(_) => BackupError::EntryLog {
                partial: self.partial.path().to_path_buf(),
            },
            FilesError::Unreadable(source) => BackupError::Unverified {
                partial: self.partial.path().to_path_buf(),
                source,
            },
        }
    }

    /// Completes the kept `.partial` as far as the target allows it.
    fn write_incomplete(&mut self, stop: &FilesError) -> Result<(), FilesError> {
        self.state.errors.push(ManifestError {
            finding_id: None,
            source: None,
            code: match stop {
                FilesError::Cancelled => ErrorCode::Cancelled,
                _ => ErrorCode::Io,
            },
            message: match stop {
                FilesError::Cancelled => "the backup was cancelled".to_owned(),
                FilesError::Target(e) => format!("the backup was interrupted: {e}"),
                FilesError::EntryLog(e) => {
                    format!("the list of saved files is damaged, some may be missing in it: {e}")
                }
                FilesError::Unreadable(e) => {
                    format!("the backup could not be read back to verify it: {e}")
                }
            },
        });
        // The token of the backup is cancelled already.
        let written = self.retract_manifest().and_then(|()| {
            self.write_manifest(
                BackupStatus::Incomplete,
                Verification::default(),
                &CancellationToken::new(),
            )
        });
        // Also without the manifest: a closed zip can be opened.
        self.close()?;
        written.map(drop)
    }

    /// Takes a manifest that is not true any more out of the container.
    pub(super) fn retract_manifest(&mut self) -> Result<(), FilesError> {
        let sink = self.sink.as_mut().ok_or_else(closed)?;
        sink.reopen().map_err(write_error)?;
        let mut pauses = PAUSES_MS.iter();
        loop {
            // A virus scanner may read it; then the sink could not remove it either when
            // it was half written.
            match (sink.retract(MANIFEST), pauses.next()) {
                (Err(_), Some(ms)) => sleep(Duration::from_millis(*ms)),
                (result, _) => return result.map_err(write_error),
            }
        }
    }

    /// Removes the journal: it is not a part of the backup, and everything in it is in
    /// the manifest now. A leftover is harmless and does not fail the backup.
    pub(super) fn remove_journal(&mut self) {
        if let Err(e) = self.journal.remove() {
            self.journal.report(&e);
        }
    }

    /// Records a temporary folder that cannot be removed.
    fn report_temp(&mut self, e: &io::Error) {
        let source = self
            .temp
            .as_ref()
            .and_then(|temp| PathTemplate::parse(temp.shown()).ok());
        let error = ManifestError {
            finding_id: None,
            source,
            code: ErrorCode::Io,
            message: format!(
                "the temporary folder could not be removed; it may hold passwords, \
                 delete it by hand: {e}"
            ),
        };
        // `stop` tries once more after `complete`.
        let index = *self.temp_error.get_or_insert(self.state.errors.len());
        match self.state.errors.get_mut(index) {
            Some(reported) => *reported = error,
            None => self.state.errors.push(error),
        }
    }

    /// The manifest without the entries. `archive_bytes` is the size of the container
    /// before the manifest is in it.
    pub(super) fn manifest(
        &self,
        status: BackupStatus,
        verification: Verification,
        archive_bytes: u64,
    ) -> BackupManifest {
        let mut totals = self.state.totals();
        totals.archive_bytes = archive_bytes;
        let report = &self.request.report;
        BackupManifest {
            format: BackupManifest::FORMAT.to_owned(),
            schema_version: BackupManifest::SCHEMA_VERSION,
            status,
            backup_id: self.backup_id,
            scan_id: report.scan_id,
            app_version: self.app_version.clone(),
            created_at: self.created_at,
            finished_at: OffsetDateTime::now_utc(),
            container: ManifestContainer {
                format: self.request.options.format,
                // Any other status stays in a plain `.partial`.
                encrypted: self.request.options.encryption.is_some()
                    && matches!(
                        status,
                        BackupStatus::Complete | BackupStatus::CompleteWithIssues
                    ),
                compression_level: self.request.options.compression_level,
            },
            environment: report.environment.clone(),
            findings: manifest_file::findings(
                &report.findings,
                &self.request.selection,
                &self.state,
                &self.env,
            ),
            entries: Vec::new(),
            exports: self.state.exports.clone(),
            locked: manifest_file::locked(&self.state),
            errors: manifest_file::errors(&self.state, &self.env),
            totals,
            verification,
        }
    }

    /// Writes `manifest.json`; returns it without the entries, and its hash.
    pub(super) fn write_manifest(
        &mut self,
        status: BackupStatus,
        verification: Verification,
        cancel: &CancellationToken,
    ) -> Result<(BackupManifest, Hashed), FilesError> {
        let sink = self.sink.as_mut().ok_or_else(closed)?;
        sink.reopen().map_err(write_error)?;
        let archive_bytes = sink.size();
        let manifest = self.manifest(status, verification, archive_bytes);
        let (Some(sink), Some(log)) = (&mut self.sink, &mut self.log) else {
            return Err(closed());
        };
        log.flush().map_err(FilesError::Target)?;
        let journal = log.read_back().map_err(FilesError::EntryLog)?;
        // Only an unfinished backup may miss entries.
        let expected = (status != BackupStatus::Incomplete).then(|| log.written());
        let json = manifest_file::reader(&manifest, journal, expected)?;
        let mut json = HashingReader::new(json);
        let entry = SinkEntry {
            archive_path: MANIFEST,
            size_hint: 0,
            mtime: Some(manifest.finished_at),
            ctime: None,
            attributes: &[],
            last: true,
        };
        match sink.add_file(&entry, &mut json, cancel) {
            Ok(_) => Ok((manifest, json.finish())),
            // The source is the journal.
            Err(SinkError::Source(e)) => Err(FilesError::EntryLog(e)),
            Err(e) => Err(write_error(e)),
        }
    }

    /// Closes the container and the journal; returns the size of the container.
    pub(super) fn close(&mut self) -> Result<u64, FilesError> {
        self.log = None;
        let sink = self.sink.take().ok_or_else(closed)?;
        sink.finish().map_err(write_error)
    }

    /// Gives the finished file `from` the first final name that is free, never replacing
    /// anything: the name may have been taken while the backup was written. Returns the
    /// name with its number, which is also free for the instructions of an encrypted
    /// backup.
    pub(super) fn rename(&self, from: &Path) -> io::Result<(PathBuf, u32)> {
        let mut number = self.number;
        let mut pauses = PAUSES_MS.iter();
        loop {
            if self.names.is_encrypted() && exists(&self.names.instructions(number)) {
                number += 1;
                continue;
            }
            let output = self.names.output(number);
            match rename_new(from, &output) {
                Ok(()) => return Ok((output, number)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists || exists(&output) => number += 1,
                // An antivirus may still read a new file.
                Err(e) => match pauses.next() {
                    Some(ms) => sleep(Duration::from_millis(*ms)),
                    None => return Err(e),
                },
            }
        }
    }
}

/// `cause`, or [`BackupError::Cleanup`] if something could not be removed after it.
pub(super) fn with_left(cause: BackupError, left: Vec<(PathBuf, io::Error)>) -> BackupError {
    let (paths, errors): (Vec<_>, Vec<_>) = left.into_iter().unzip();
    match errors.into_iter().next() {
        None => cause,
        Some(source) => BackupError::Cleanup {
            paths,
            source,
            cause: Some(Box::new(cause)),
        },
    }
}

/// `io::Error` cannot be cloned; the OS code is what matters.
pub(super) fn copy_of(e: &io::Error) -> io::Error {
    match e.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::new(e.kind(), e.to_string()),
    }
}

/// A failure to write the container.
pub(super) fn write_error(e: SinkError) -> FilesError {
    match e {
        SinkError::Cancelled => FilesError::Cancelled,
        SinkError::Target(e) => FilesError::Target(e),
        e => FilesError::Target(io::Error::other(e)),
    }
}
