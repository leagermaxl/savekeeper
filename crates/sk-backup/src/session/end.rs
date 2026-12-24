//! The end of a session: a finished backup under its final name, or a stop
//! (FR-10-07, FR-10-08, SPEC-10 §5).

use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

use sk_core::config::BackupFormat;
use sk_core::fs::rename_new;
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;
use time::OffsetDateTime;

use super::names::exists;
use super::owned::{self, Kind, PAUSES_MS};
use super::{closed, manifest_file, BackupSession};
use crate::files::FilesError;
use crate::sink::{SinkEntry, SinkError};
use crate::{
    BackupError, BackupManifest, BackupResult, BackupStatus, ErrorCode, ManifestContainer,
    ManifestError, Verification,
};

/// The last file of a backup (§4.2).
const MANIFEST: &str = "manifest.json";

impl BackupSession {
    /// See [`finalize`](super::finalize).
    pub(super) fn finish(
        mut self,
        cancel: &CancellationToken,
    ) -> Result<BackupResult, BackupError> {
        let keep = self.request.options.keep_partial_on_cancel;
        let manifest = match self.complete(cancel) {
            Ok(manifest) => manifest,
            Err(stop) => return Err(self.stop(stop, keep)),
        };
        let output_path = match self.rename() {
            Ok(path) => path,
            Err(source) => {
                // A complete backup is not thrown away for its name.
                self.partial.keep();
                return Err(BackupError::Rename {
                    partial: self.partial.path().to_path_buf(),
                    source,
                });
            }
        };
        self.partial.keep(); // Nothing has this name any more.
        Ok(BackupResult {
            output_path,
            status: manifest.status,
            manifest,
        })
    }

    /// Writes the rest of the container and closes it. After an error the container is
    /// not complete; once it is, nothing here may fail, because the caller throws an
    /// incomplete one away.
    fn complete(&mut self, cancel: &CancellationToken) -> Result<BackupManifest, FilesError> {
        if let Some(e) = self.broken.take() {
            return Err(FilesError::Target(e));
        }
        if cancel.is_cancelled() {
            return Err(FilesError::Cancelled);
        }
        if let Err(e) = self.remove_temp() {
            self.report_temp(&e);
        }

        // T-10-13: `report.html`, `README.txt` and `logs/backup.log` go here.

        let status = if self.state.locked.is_empty() && self.state.errors.is_empty() {
            BackupStatus::Complete
        } else {
            BackupStatus::CompleteWithIssues
        };
        let mut manifest = self.write_manifest(status, cancel)?;
        // Also puts it on the disk: that must be done before it gets the final name.
        manifest.totals.archive_bytes = self.close()?;

        // T-10-11: verification of the closed container (`options.verify`); until then
        // `verification.performed` is `false`.
        // T-10-12: encryption of the verified zip.

        self.remove_journal();
        Ok(manifest)
    }

    /// Ends the backup without a result; the error tells why and what is left.
    pub(super) fn stop(mut self, stop: FilesError, keep: bool) -> BackupError {
        let mut left = Vec::new();
        if let Err(e) = self.remove_temp() {
            self.report_temp(&e);
            left.extend(self.temp.as_mut().map(|temp| {
                temp.keep(); // Reported here.
                (temp.path().to_path_buf(), e)
            }));
        }
        let damaged = matches!(stop, FilesError::EntryLog(_));
        let partial = if keep || damaged {
            self.partial.keep();
            self.journal.keep();
            // A damaged journal stays: it may tell more than the manifest made of it.
            if self.write_incomplete(&stop).is_ok() && !damaged {
                self.remove_journal();
            }
            Some(self.partial.path().to_path_buf())
        } else {
            // Open files cannot be removed.
            self.sink = None;
            self.log = None;
            let mut files = vec![&mut self.partial];
            if self.request.options.format == BackupFormat::Zip {
                // That of a `dir` backup is in its folder.
                files.push(&mut self.journal);
            }
            for file in files {
                if let Err(e) = file.remove() {
                    left.push((file.path().to_path_buf(), e));
                }
            }
            None
        };
        let cause = self.error(stop, partial);
        let mut errors = Vec::new();
        let mut paths = Vec::new();
        for (path, e) in left {
            paths.push(path);
            errors.push(e);
        }
        match errors.into_iter().next() {
            None => cause,
            Some(source) => BackupError::Cleanup {
                paths,
                source,
                cause: Some(Box::new(cause)),
            },
        }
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
        }
    }

    /// Completes the kept `.partial` as far as the target allows it.
    fn write_incomplete(&mut self, stop: &FilesError) -> Result<(), FilesError> {
        self.state.errors.push(ManifestError {
            finding_id: None,
            source: None,
            code: match stop {
                FilesError::Cancelled => ErrorCode::Cancelled,
                FilesError::Target(_) | FilesError::EntryLog(_) => ErrorCode::Io,
            },
            message: match stop {
                FilesError::Cancelled => "the backup was cancelled".to_owned(),
                FilesError::Target(e) => format!("the backup was interrupted: {e}"),
                FilesError::EntryLog(e) => {
                    format!("the list of saved files is damaged, some may be missing in it: {e}")
                }
            },
        });
        if self.request.options.format == BackupFormat::Dir {
            // Half written, and a virus scanner did not let the sink remove it.
            let written = self.partial.path().join(MANIFEST);
            if exists(&written) {
                owned::remove(&written, Kind::File).map_err(FilesError::Target)?;
            }
        }
        // The token of the backup is cancelled already.
        let written = self.write_manifest(BackupStatus::Incomplete, &CancellationToken::new());
        // Also without the manifest: a closed zip can be opened.
        self.close()?;
        written.map(drop)
    }

    /// Removes the journal: it is not a part of the backup, and everything in it is in
    /// the manifest now. A leftover is harmless and does not fail the backup.
    fn remove_journal(&mut self) {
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
        self.state.errors.push(ManifestError {
            finding_id: None,
            source,
            code: ErrorCode::Io,
            message: format!(
                "the temporary folder could not be removed; it may hold passwords, \
                 delete it by hand: {e}"
            ),
        });
    }

    /// Writes `manifest.json` and returns it without the entries.
    fn write_manifest(
        &mut self,
        status: BackupStatus,
        cancel: &CancellationToken,
    ) -> Result<BackupManifest, FilesError> {
        let (Some(sink), Some(log)) = (&mut self.sink, &mut self.log) else {
            return Err(closed());
        };
        log.flush().map_err(FilesError::Target)?;
        let journal = log.read_back().map_err(FilesError::EntryLog)?;
        // Only an unfinished backup may miss entries.
        let expected = (status != BackupStatus::Incomplete).then(|| log.written());
        let mut totals = self.state.totals();
        // The size of the archive with the manifest in it cannot be in the manifest.
        totals.archive_bytes = sink.size();
        let finished_at = OffsetDateTime::now_utc();
        let report = &self.request.report;
        let manifest = BackupManifest {
            format: BackupManifest::FORMAT.to_owned(),
            schema_version: BackupManifest::SCHEMA_VERSION,
            status,
            backup_id: self.backup_id,
            scan_id: report.scan_id,
            app_version: self.app_version.clone(),
            created_at: self.created_at,
            finished_at,
            container: ManifestContainer {
                format: self.request.options.format,
                encrypted: false,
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
            verification: Verification::default(),
        };
        let mut json = manifest_file::reader(&manifest, journal, expected)?;
        let entry = SinkEntry {
            archive_path: MANIFEST,
            size_hint: 0,
            mtime: Some(finished_at),
            ctime: None,
            attributes: &[],
            last: true,
        };
        match sink.add_file(&entry, &mut json, cancel) {
            Ok(_) => Ok(manifest),
            Err(SinkError::Cancelled) => Err(FilesError::Cancelled),
            Err(SinkError::Target(e)) => Err(FilesError::Target(e)),
            // The source is the journal.
            Err(SinkError::Source(e)) => Err(FilesError::EntryLog(e)),
            Err(e) => Err(FilesError::Target(io::Error::other(e))),
        }
    }

    /// Closes the container and the journal; returns the size of the container.
    fn close(&mut self) -> Result<u64, FilesError> {
        self.log = None;
        let sink = self.sink.take().ok_or_else(closed)?;
        sink.finish().map_err(|e| match e {
            SinkError::Target(e) => FilesError::Target(e),
            e => FilesError::Target(io::Error::other(e)),
        })
    }

    /// Gives the `.partial` the first final name that is free, never replacing anything:
    /// the name may have been taken while the backup was written.
    fn rename(&self) -> io::Result<PathBuf> {
        let mut number = self.number;
        let mut pauses = PAUSES_MS.iter();
        loop {
            let output = self.names.output(number);
            match rename_new(self.partial.path(), &output) {
                Ok(()) => return Ok(output),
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
