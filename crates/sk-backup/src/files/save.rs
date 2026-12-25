//! Writing of single entries: a file with retries (FR-10-05), an empty folder,
//! a link; processes of locked files (FR-10-06).

use std::error::Error;
use std::path::Path;

use sk_core::fs::{CloudState, EntryKind as FsEntryKind, EntryMeta, ReparseKind};
use sk_core::model::Finding;
use sk_core::privacy::redact;
use sk_core::template::PathTemplate;

use super::{links, FileJob, FilePhase, FilesError, LockedFile};
use crate::archive_path::ArchivePath;
use crate::sink::{attributes_of, SinkEntry, SinkError};
use crate::source::{
    open_source, wait, with_retries, Hashed, HashingReader, OpenError, SourceMeta,
};
use crate::{EntryFlag, EntryKind, ErrorCode, LockedProcess, ManifestEntry, RetryPolicy};

/// Locked files checked for their processes between two checks of `cancel`.
const LOCKERS_BATCH: usize = 16;

/// The retries cover the whole entry, not only the opening.
pub(crate) const OPEN_ONCE: RetryPolicy = RetryPolicy {
    attempts: 0,
    delays_ms: Vec::new(),
};

/// End of an attempt to copy a file that is not to be repeated.
enum Copied {
    Saved {
        meta: SourceMeta,
        hashed: Hashed,
        changed: bool,
    },
    /// The container did not take it.
    Rejected(SinkError),
}

impl FilePhase<'_> {
    /// Writes a listed file; a cloud-only one is not opened (FR-10-15).
    pub(super) fn write_file(
        &mut self,
        finding: &Finding,
        path: &Path,
        source: PathTemplate,
        archive: Option<ArchivePath>,
        meta: &EntryMeta,
    ) -> Result<(), FilesError> {
        let Some(archive) = archive else {
            self.name_error(finding, source);
            return Ok(());
        };
        let job = FileJob {
            finding: finding.id.clone(),
            path: path.to_path_buf(),
            source,
            archive,
            size: meta.size,
        };
        if meta.cloud == CloudState::CloudOnly {
            self.open_error(job, &OpenError::CloudOnly);
            return Ok(());
        }
        self.save_file(job)
    }

    /// Copies a file into the container and logs its entry.
    ///
    /// A sharing or lock violation, at opening or in the middle of reading,
    /// repeats the whole entry by the retry policy; then the file goes to
    /// `locked`. Any other failure of the source is recorded and `Ok`.
    ///
    /// To retry a [`LockedFile`] later, take it out of `state.locked` and
    /// decrement `locked` of its finding's outcome before every call
    /// ([`retry_locked`](Self::retry_locked)): a file that is still locked is
    /// counted and listed again.
    pub fn save_file(&mut self, job: FileJob) -> Result<(), FilesError> {
        let current = redact(job.source.as_str(), self.env);
        let cancel = self.cancel;
        let copied = with_retries(self.retry, &mut |delay| wait(delay, cancel), &mut || {
            let mut file = open_source(&job.path, &OPEN_ONCE, cancel)?;
            let meta = file.meta().clone();
            let entry = SinkEntry {
                archive_path: &job.archive.path,
                size_hint: meta.size,
                mtime: meta.mtime,
                ctime: meta.ctime,
                attributes: &meta.attributes(),
                last: false,
            };
            let mut content = HashingReader::new(self.progress.reader(&mut file, &current));
            let written = self.sink.add_file(&entry, &mut content, cancel);
            let hashed = content.finish();
            match written {
                Ok(_) => Ok(Copied::Saved {
                    changed: file.changed_during_read(hashed.bytes),
                    meta,
                    hashed,
                }),
                Err(SinkError::Source(e)) => Err(OpenError::from_io(e)),
                Err(e) => Ok(Copied::Rejected(e)),
            }
        });
        match copied {
            Ok(Copied::Saved {
                meta,
                hashed,
                changed,
            }) => {
                let mut flags = job.archive.flags();
                if changed {
                    flags.insert(0, EntryFlag::ChangedDuringRead);
                    self.state.add_changed(&job.finding, &job.source);
                }
                self.log(&ManifestEntry {
                    finding_id: job.finding.clone(),
                    kind: EntryKind::File,
                    source: job.source,
                    archive_path: job.archive.path,
                    original_name: job.archive.original_name,
                    size: hashed.bytes,
                    mtime: meta.mtime,
                    ctime: meta.ctime,
                    attributes: meta.attributes(),
                    blake3: Some(hashed.blake3),
                    flags,
                    link_target: None,
                })?;
                let outcome = self.state.outcome(&job.finding);
                outcome.files += 1;
                outcome.bytes += hashed.bytes;
                self.progress.file_done(hashed.bytes, &current);
                Ok(())
            }
            Ok(Copied::Rejected(e)) => {
                let message = rejection(e)?;
                self.error(&job.finding, job.source, ErrorCode::NameInvalid, message);
                Ok(())
            }
            Err(OpenError::Cancelled) => Err(FilesError::Cancelled),
            Err(e) => {
                self.open_error(job, &e);
                Ok(())
            }
        }
    }

    /// Records a file that could not be read.
    fn open_error(&mut self, job: FileJob, e: &OpenError) {
        let outcome = self.state.outcome(&job.finding);
        match e {
            OpenError::Locked(_) => {
                outcome.locked += 1;
                self.state.locked.push(LockedFile {
                    job,
                    processes: Vec::new(),
                });
                return;
            }
            OpenError::CloudOnly => {
                outcome.cloud_only_files += 1;
                outcome.cloud_only_bytes += job.size;
            }
            _ => {}
        }
        // The OS message alone; the code already says the rest.
        let message = e
            .source()
            .map_or_else(|| e.to_string(), ToString::to_string);
        self.error(&job.finding, job.source, e.code(), message);
    }

    /// Writes an empty folder.
    pub(super) fn write_empty_dir(
        &mut self,
        finding: &Finding,
        source: PathTemplate,
        archive: Option<ArchivePath>,
        meta: &EntryMeta,
    ) -> Result<(), FilesError> {
        let Some(archive) = archive else {
            self.name_error(finding, source);
            return Ok(());
        };
        let entry = no_content(finding, EntryKind::Dir, source, archive, meta);
        let written = self.sink.add_dir(&SinkEntry {
            archive_path: &entry.archive_path,
            size_hint: 0,
            mtime: entry.mtime,
            ctime: entry.ctime,
            attributes: &entry.attributes,
            last: false,
        });
        match written {
            Ok(()) => self.log(&entry),
            Err(e) => {
                let message = rejection(e)?;
                self.error(&finding.id, entry.source, ErrorCode::NameInvalid, message);
                Ok(())
            }
        }
    }

    /// Records the link at `path` in a finding with the root `root` (§4.3):
    /// only a manifest entry, nothing in the container.
    pub(super) fn write_link(
        &mut self,
        finding: &Finding,
        path: &Path,
        root: &Path,
        source: PathTemplate,
        archive: Option<ArchivePath>,
        meta: &EntryMeta,
    ) -> Result<(), FilesError> {
        let Some(archive) = archive else {
            self.name_error(finding, source);
            return Ok(());
        };
        if let FsEntryKind::Reparse(ReparseKind::Other(tag)) = meta.kind {
            // Not a link we know: its content may matter and is not saved.
            self.error(
                &finding.id,
                source.clone(),
                ErrorCode::Io,
                format!("unsupported reparse point {tag:#010x}"),
            );
        }
        let mut entry = no_content(finding, EntryKind::Symlink, source, archive, meta);
        entry.link_target = links::read(path, root, self.env);
        self.log(&entry)
    }

    fn log(&mut self, entry: &ManifestEntry) -> Result<(), FilesError> {
        self.log.append(entry).map_err(FilesError::Target)
    }

    fn name_error(&mut self, finding: &Finding, source: PathTemplate) {
        self.error(
            &finding.id,
            source,
            ErrorCode::NameInvalid,
            "the path has no valid file name".to_owned(),
        );
    }

    /// Finds the processes that hold the locked files from index `from` on.
    /// Without them (Restart Manager failed, cancelled) the files stay locked
    /// with an empty list.
    pub(super) fn find_lockers(&mut self, from: usize) {
        let locked = self.state.locked.get_mut(from..).unwrap_or_default();
        for batch in locked.chunks_mut(LOCKERS_BATCH) {
            if self.cancel.is_cancelled() {
                return;
            }
            let paths: Vec<_> = batch.iter().map(|file| file.job.path.clone()).collect();
            let Ok(found) = crate::find_lockers(&paths) else {
                continue;
            };
            for (file, (_, processes)) in batch.iter_mut().zip(found) {
                file.processes = processes
                    .into_iter()
                    .map(|p| LockedProcess {
                        name: p.name,
                        pid: p.pid,
                        app_name: p.app_name,
                    })
                    .collect();
            }
        }
    }
}

/// Text of a `name_invalid` error if the container rejected only this entry;
/// `Err` if the phase must stop.
pub(crate) fn rejection(e: SinkError) -> Result<String, FilesError> {
    match e {
        SinkError::Duplicate(_) | SinkError::InvalidPath(_) => Ok(e.to_string()),
        SinkError::Cancelled => Err(FilesError::Cancelled),
        SinkError::Target(e) | SinkError::Source(e) => Err(FilesError::Target(e)),
        SinkError::Damaged => Err(FilesError::Target(std::io::Error::other(e))),
    }
}

/// Manifest entry of a folder or a link.
fn no_content(
    finding: &Finding,
    kind: EntryKind,
    source: PathTemplate,
    archive: ArchivePath,
    meta: &EntryMeta,
) -> ManifestEntry {
    ManifestEntry {
        finding_id: finding.id.clone(),
        kind,
        source,
        flags: archive.flags(),
        archive_path: archive.path,
        original_name: archive.original_name,
        size: 0,
        mtime: meta.mtime,
        ctime: meta.ctime,
        attributes: attributes_of(meta.attrs),
        blake3: None,
        link_target: None,
    }
}
