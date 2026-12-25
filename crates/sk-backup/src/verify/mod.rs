//! Verification of a written backup (FR-10-09, SPEC-10 §4.3, T-10-11): the finished
//! container is opened again and every file in it is compared with the list the manifest
//! is made of.
//!
//! `manifest.json` cannot hold the result of its own check. So [`verify`] checks the
//! container before the manifest is added, and [`check_manifest`] the manifest and the
//! rest of the directory after that.

mod archive;
mod folder;
pub(crate) mod raw_file;

use std::fs::File;
use std::io::{self, BufRead, BufReader, ErrorKind, Read};
use std::path::Path;

use serde::Deserialize;
use sk_core::CancellationToken;

use crate::files::{Lines, Progress};
use crate::sink::Layout;
use crate::source::{self, wait, with_retries, Hashed, HashingReader};
use crate::{
    BackupManifest, BackupStatus, EntryKind, ExportFile, ManifestEntry, RetryPolicy, Verification,
    VerificationMismatch,
};

use archive::Archive;
use folder::Folder;
use raw_file::{Buffer, RawFile};

/// Mismatches kept for the manifest, of a damaged archive every file is one; and the same
/// number of foreign files.
pub(crate) const MAX_LISTED: usize = 1000;
/// [`VerificationMismatch::archive_path`] of the directory of a `zip`.
pub(crate) const DIRECTORY: &str = "";
/// Bytes hashed between two checks of the cancellation.
const CHUNK: usize = 1 << 20;

/// Why the verification has no result.
#[derive(Debug)]
pub(crate) enum VerifyError {
    /// Cancelled by the user.
    Cancelled,
    /// The container cannot be read at all, e.g. the drive was removed.
    Unreadable(io::Error),
    /// The journal is not what was written into it.
    EntryLog(io::Error),
}

/// What is verified, and against what.
pub(crate) struct Job<'a> {
    /// The finished container, without `manifest.json`.
    pub container: &'a Path,
    /// The directory of a `zip`; `None` for a folder.
    pub layout: Option<Layout>,
    /// Files in a folder that are not a part of the backup.
    pub ignored: &'a [&'a str],
    /// Files of the exports and the registry.
    pub files: Vec<&'a ExportFile>,
    /// `report.html` and `README.txt`. They are checked, but not counted: they are not
    /// saved data and not in the manifest.
    pub service_files: &'a [ExportFile],
    /// The entries of the others, `entries.jsonl` at its start ...
    pub journal: File,
    /// ... and what must be in it.
    pub lines: &'a Lines,
    /// Counters for the events.
    pub progress: Progress,
    /// Retries of a file that another program holds.
    pub retry: &'a RetryPolicy,
    /// Cancellation of the backup.
    pub cancel: &'a CancellationToken,
}

/// Result of [`verify`].
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    /// For the manifest.
    pub verification: Verification,
    /// Mismatches that are not listed there.
    pub not_listed: u64,
    /// Files in a folder that the backup did not write, such as `desktop.ini`. What is
    /// saved is not harmed by them.
    pub foreign: Vec<String>,
    /// Foreign files that are not listed there.
    pub foreign_not_listed: u64,
}

/// A container that is read back.
trait Contents {
    /// Opens a file; it counts as known then.
    fn open(&mut self, archive_path: &str) -> Result<Box<dyn Read + '_>, OpenError>;
    /// Whether there is a folder; it counts as known then.
    fn has_folder(&mut self, archive_path: &str) -> bool;
    /// Fails if the container is not there any more.
    fn check_access(&self) -> io::Result<()>;
    /// Calls `found` with everything that is not known.
    fn unknown(
        &mut self,
        cancel: &CancellationToken,
        found: &mut dyn FnMut(Unknown, &str),
    ) -> Result<(), VerifyError>;
}

/// Something in the container that the backup did not write.
#[derive(Debug, Clone, Copy)]
enum Unknown {
    /// The container is not what was written.
    Mismatch,
    /// Another program put a file next to the saved ones.
    Foreign,
}

/// Why a file of the container cannot be read.
#[derive(Debug)]
enum OpenError {
    /// It is not there, or the container is damaged.
    Damaged,
    /// The OS failed.
    Os(io::Error),
    /// Cancelled while waiting for another program.
    Cancelled,
}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        match e.raw_os_error() {
            Some(_) => Self::Os(e),
            None => Self::Damaged,
        }
    }
}

impl From<OpenError> for io::Error {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::Os(e) => e,
            OpenError::Damaged => ErrorKind::InvalidData.into(),
            OpenError::Cancelled => ErrorKind::Interrupted.into(),
        }
    }
}

/// Reads back everything in the container. Differences are in the result, not errors.
pub(crate) fn verify(job: Job<'_>) -> Result<Outcome, VerifyError> {
    let mut pass = Pass {
        outcome: Outcome::default(),
        progress: job.progress,
        cancel: job.cancel,
        chunk: vec![0; CHUNK],
    };
    pass.check_cancelled()?;
    let opener = Opener {
        retry: job.retry,
        cancel: job.cancel,
    };
    let mut contents: Box<dyn Contents> = match &job.layout {
        Some(layout) => {
            let mut archive = Archive::open(job.container, opener).map_err(|e| match e {
                OpenError::Cancelled => VerifyError::Cancelled,
                e => VerifyError::Unreadable(e.into()),
            })?;
            let intact = archive.has_layout(layout);
            if !intact.map_err(VerifyError::Unreadable)? {
                pass.mismatch(DIRECTORY, None, None);
            }
            Box::new(archive)
        }
        None => Box::new(Folder::new(job.container, job.ignored, opener)),
    };
    for file in job.files {
        let path = &file.archive_path;
        pass.file(&mut *contents, path, file.size, &file.blake3, path)?;
    }
    pass.entries(&mut *contents, job.journal, job.lines)?;
    for file in job.service_files {
        pass.compare(
            &mut *contents,
            &file.archive_path,
            file.size,
            &file.blake3,
            None,
        )?;
    }
    contents.unknown(job.cancel, &mut |kind, path| match kind {
        Unknown::Mismatch => pass.mismatch(path, None, None),
        Unknown::Foreign => pass.foreign(path),
    })?;
    pass.check_cancelled()?;
    let verification = &mut pass.outcome.verification;
    verification.performed = true;
    verification.ok = verification.mismatches.is_empty();
    Ok(pass.outcome)
}

/// Checks the finished backup after `manifest.json` was added: it is there as `written`,
/// says what `manifest` says, and the directory of a `zip` still has everything else as
/// `before`. `Ok(Some)` is what is wrong.
pub(crate) fn check_manifest(
    container: &Path,
    layouts: Option<(Layout, Layout)>,
    archive_path: &str,
    written: &Hashed,
    manifest: &BackupManifest,
    retry: &RetryPolicy,
) -> io::Result<Option<VerificationMismatch>> {
    // It is too late to cancel.
    let cancel = CancellationToken::new();
    let opener = Opener {
        retry,
        cancel: &cancel,
    };
    let mut added = true;
    let mut contents: Box<dyn Contents> = match &layouts {
        Some((before, after)) => {
            let mut archive = Archive::open(container, opener)?;
            added = archive.has_added(before, after, archive_path)?;
            Box::new(archive)
        }
        None => Box::new(Folder::new(container, &[], opener)),
    };
    let read = match contents.open(archive_path) {
        Ok(content) => read_manifest(content),
        Err(e) => Err(e),
    };
    let actual = match read {
        Ok((hashed, head)) => {
            let same = head.status == manifest.status && head.verification == manifest.verification;
            if added && same && hashed == *written {
                return Ok(None);
            }
            Some(hashed.blake3)
        }
        Err(e @ (OpenError::Os(_) | OpenError::Cancelled)) => return Err(e.into()),
        Err(OpenError::Damaged) => {
            contents.check_access()?;
            None
        }
    };
    Ok(Some(VerificationMismatch {
        archive_path: archive_path.to_owned(),
        expected_blake3: Some(written.blake3.clone()),
        actual_blake3: actual,
    }))
}

/// The part of the manifest that tells whether to trust the backup.
#[derive(Deserialize)]
struct Head {
    status: BackupStatus,
    verification: Verification,
}

/// Parses the whole manifest without keeping its entries.
fn read_manifest(content: impl Read) -> Result<(Hashed, Head), OpenError> {
    let mut content = BufReader::with_capacity(1 << 16, HashingReader::new(content));
    let head = serde_json::from_reader(&mut content).map_err(|e| {
        if e.is_io() {
            OpenError::from(io::Error::from(e))
        } else {
            OpenError::Damaged
        }
    })?;
    Ok((content.into_inner().finish(), head))
}

/// The state of [`verify`].
struct Pass<'a> {
    outcome: Outcome,
    progress: Progress,
    cancel: &'a CancellationToken,
    chunk: Vec<u8>,
}

impl Pass<'_> {
    fn check_cancelled(&self) -> Result<(), VerifyError> {
        if self.cancel.is_cancelled() {
            return Err(VerifyError::Cancelled);
        }
        Ok(())
    }

    fn mismatch(&mut self, path: &str, expected: Option<&str>, actual: Option<String>) {
        let mismatches = &mut self.outcome.verification.mismatches;
        if mismatches.len() == MAX_LISTED {
            self.outcome.not_listed += 1;
            return;
        }
        mismatches.push(VerificationMismatch {
            archive_path: path.to_owned(),
            expected_blake3: expected.map(str::to_owned),
            actual_blake3: actual,
        });
    }

    fn foreign(&mut self, path: &str) {
        if self.outcome.foreign.len() == MAX_LISTED {
            self.outcome.foreign_not_listed += 1;
        } else {
            self.outcome.foreign.push(path.to_owned());
        }
    }

    /// Compares everything the journal lists.
    fn entries(
        &mut self,
        contents: &mut dyn Contents,
        journal: File,
        expected: &Lines,
    ) -> Result<(), VerifyError> {
        let mut journal = BufReader::with_capacity(1 << 16, journal);
        let mut lines = Lines::default();
        let mut line = Vec::new();
        loop {
            self.check_cancelled()?;
            line.clear();
            let read = journal.read_until(b'\n', &mut line);
            if read.map_err(VerifyError::EntryLog)? == 0 {
                break;
            }
            lines.add(&line);
            let entry: ManifestEntry =
                serde_json::from_slice(&line).map_err(|e| VerifyError::EntryLog(e.into()))?;
            let path = &entry.archive_path;
            match entry.kind {
                EntryKind::File => {
                    let blake3 = entry.blake3.as_deref().unwrap_or_default();
                    self.file(contents, path, entry.size, blake3, entry.source.as_str())?;
                }
                EntryKind::Dir if !contents.has_folder(path) => self.mismatch(path, None, None),
                // Only the manifest has links.
                EntryKind::Dir | EntryKind::Symlink => {}
            }
        }
        if lines != *expected {
            return Err(VerifyError::EntryLog(io::Error::other(
                "entries.jsonl is damaged",
            )));
        }
        Ok(())
    }

    /// Compares and counts one saved file; `shown` is its name in the events.
    fn file(
        &mut self,
        contents: &mut dyn Contents,
        path: &str,
        size: u64,
        blake3: &str,
        shown: &str,
    ) -> Result<(), VerifyError> {
        self.compare(contents, path, size, blake3, Some(shown))?;
        self.outcome.verification.checked_files += 1;
        self.progress.file_done(size, shown);
        Ok(())
    }

    /// Compares one file; its bytes are progress if it has a name for the events.
    fn compare(
        &mut self,
        contents: &mut dyn Contents,
        path: &str,
        size: u64,
        blake3: &str,
        shown: Option<&str>,
    ) -> Result<(), VerifyError> {
        self.check_cancelled()?;
        let read = match contents.open(path) {
            Ok(content) => self.hash(content, shown)?,
            Err(e) => Err(e),
        };
        match read {
            Ok(hashed) if hashed.bytes == size && hashed.blake3 == blake3 => {}
            Ok(hashed) => self.mismatch(path, Some(blake3), Some(hashed.blake3)),
            Err(OpenError::Cancelled) => return Err(VerifyError::Cancelled),
            Err(_) => {
                // One file is damaged or on a bad sector, or the drive is gone.
                contents.check_access().map_err(VerifyError::Unreadable)?;
                self.mismatch(path, Some(blake3), None);
            }
        }
        Ok(())
    }

    /// Reads a file to its end.
    fn hash(
        &mut self,
        content: impl Read,
        shown: Option<&str>,
    ) -> Result<Result<Hashed, OpenError>, VerifyError> {
        let content: Box<dyn Read + '_> = match shown {
            Some(shown) => Box::new(self.progress.reader(content, shown)),
            None => Box::new(content),
        };
        let mut content = HashingReader::new(content);
        loop {
            match content.read(&mut self.chunk) {
                Ok(0) => return Ok(Ok(content.finish())),
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Ok(Err(e.into())),
            }
            if self.cancel.is_cancelled() {
                return Err(VerifyError::Cancelled);
            }
        }
    }
}

/// Opens a file the backup has written to read it from the disk, with retries.
pub(crate) fn open_raw(
    path: &Path,
    retry: &RetryPolicy,
    cancel: &CancellationToken,
) -> Result<impl Read, VerifyError> {
    let opener = Opener { retry, cancel };
    opener.open(path, &mut None).map_err(|e| match e {
        OpenError::Cancelled => VerifyError::Cancelled,
        e => VerifyError::Unreadable(e.into()),
    })
}

/// How a file that another program holds is opened (FR-10-05).
#[derive(Clone, Copy)]
struct Opener<'a> {
    retry: &'a RetryPolicy,
    cancel: &'a CancellationToken,
}

impl Opener<'_> {
    /// Opens `path`; `buffer` is used if there is one, and left there after an error.
    fn open(self, path: &Path, buffer: &mut Option<Buffer>) -> Result<RawFile, OpenError> {
        let opened = with_retries(self.retry, &mut |d| wait(d, self.cancel), &mut || {
            RawFile::open(path, buffer.take().unwrap_or_else(Buffer::new)).map_err(|(e, b)| {
                *buffer = Some(b);
                source::OpenError::from_io(e)
            })
        });
        opened.map_err(|e| match e {
            source::OpenError::Cancelled => OpenError::Cancelled,
            source::OpenError::Locked(e)
            | source::OpenError::NotFound(e)
            | source::OpenError::AccessDenied(e)
            | source::OpenError::PathTooLong(e)
            | source::OpenError::Io(e) => OpenError::Os(e),
            source::OpenError::CloudOnly | source::OpenError::NotAFile => OpenError::Damaged,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// Endless content that cancels the backup after the first read.
    struct Endless(CancellationToken);

    impl Read for Endless {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            assert!(!self.0.is_cancelled(), "read on after the cancellation");
            self.0.cancel();
            Ok(buf.len())
        }
    }

    #[test]
    fn cancellation_stops_in_the_middle_of_a_file() {
        let cancel = CancellationToken::new();
        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let mut pass = Pass {
            outcome: Outcome::default(),
            progress: Progress::new(events, 0, 0),
            cancel: &cancel,
            chunk: vec![0; CHUNK],
        };
        let result = pass.hash(Endless(cancel.clone()), Some("x"));
        assert!(matches!(result, Err(VerifyError::Cancelled)));
    }
}
