//! Errors of the backup API (SPEC-10 §4.1).

use std::io;
use std::path::PathBuf;

use crate::{BackupManifest, EstimateBlocker};

/// Failure of a backup operation.
///
/// `partial` is the unfinished backup that was kept (`keep_partial_on_cancel`, FR-10-08,
/// or an error after all files were written, §4.3); it is never encrypted
/// or, from [`retry_locked`](crate::retry_locked), still belongs to the session.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum BackupError {
    /// The target folder exists, but its volume cannot be queried (`estimate`, §4.6), or
    /// the `.partial` cannot be created in it.
    #[error("cannot use the backup target {path}: {source}")]
    Target {
        /// The target folder.
        path: PathBuf,
        /// The OS error.
        #[source]
        source: io::Error,
    },
    /// [`estimate`](crate::estimate()) has blockers (FR-10-03); nothing was written.
    #[error("the backup cannot start: {blockers:?}")]
    Blocked {
        /// The blockers, never empty.
        blockers: Vec<EstimateBlocker>,
    },
    /// The passphrase is too short (§4.7); nothing was written.
    #[error("the passphrase has less than {min_chars} characters")]
    PassphraseTooShort {
        /// Characters it needs at least.
        min_chars: usize,
    },
    /// Cancelled by the user (FR-10-08).
    #[error("the backup was cancelled")]
    Cancelled {
        /// The kept `.partial`.
        partial: Option<PathBuf>,
    },
    /// The target disk is full (§5).
    #[error("the target disk is full, the backup needs about {required_bytes} bytes: {source}")]
    DiskFull {
        /// Free space the backup needs by its estimate.
        required_bytes: u64,
        /// The kept `.partial`.
        partial: Option<PathBuf>,
        /// The OS error.
        #[source]
        source: io::Error,
    },
    /// The backup cannot be written for another reason, e.g. the drive was removed (§5).
    #[error("cannot write the backup: {source}")]
    TargetLost {
        /// The kept `.partial`.
        partial: Option<PathBuf>,
        /// The OS error.
        #[source]
        source: io::Error,
    },
    /// The backup is written, but it could not be encrypted, or the encrypted file could not
    /// be decrypted again (§4.7). The complete backup is always kept, **not encrypted**.
    #[error("the backup is written, but {partial} is not encrypted: {source}")]
    NotEncrypted {
        /// The complete plain `.zip.partial`.
        partial: PathBuf,
        /// The manifest that is in it, without the entries: it tells what is not saved. Its
        /// `container` describes the encrypted backup that was wanted.
        manifest: Box<BackupManifest>,
        /// What failed.
        #[source]
        source: io::Error,
    },
    /// Everything is written, but the `.partial` cannot get its final name. It is always
    /// kept: renaming it by hand gives the finished backup.
    #[error("the backup is written, but {partial} cannot be renamed: {source}")]
    Rename {
        /// The complete `.partial`; of an encrypted backup the encrypted one.
        partial: PathBuf,
        /// The complete plain `.zip.partial`, which also stays after an encryption.
        unencrypted_copy: Option<PathBuf>,
        /// The manifest that is in it, without the entries: it tells what is not saved.
        manifest: Box<BackupManifest>,
        /// The OS error.
        #[source]
        source: io::Error,
    },
    /// `entries.jsonl`, the list of saved files that the manifest is made of, is not what
    /// the backup has written: another program changed it, or the disk is failing. The
    /// `.partial` is always kept, with a manifest with the status `incomplete`.
    #[error("the list of saved files is damaged, the backup is not finished: {partial}")]
    EntryLog {
        /// The kept `.partial`.
        partial: PathBuf,
    },
    /// The backup is written, but it cannot be read back to verify it (FR-10-09), e.g. the
    /// drive was removed. The `.partial` is always kept: nothing in it is known to be wrong.
    #[error("the backup is written, but {partial} cannot be verified: {source}")]
    Unverified {
        /// The kept `.partial`.
        partial: PathBuf,
        /// The OS error.
        #[source]
        source: io::Error,
    },
    /// The path given to [`remove_stale_partial`](crate::remove_stale_partial()) is not what
    /// an interrupted backup leaves, or nothing is there; nothing was deleted.
    #[error("{path} is not an unfinished backup of SaveKeeper, nothing was deleted")]
    NotStalePartial {
        /// The refused path.
        path: PathBuf,
    },
    /// Files of an unfinished backup could not be removed. The temporary folder among
    /// them may hold Wi-Fi keys, so the user must know.
    #[error("files of the unfinished backup could not be removed ({paths:?}): {source}")]
    Cleanup {
        /// What is left.
        paths: Vec<PathBuf>,
        /// The first OS error.
        #[source]
        source: io::Error,
        /// Why the backup ended; `None` after [`abort`](crate::abort) and
        /// [`remove_stale_partial`](crate::remove_stale_partial()).
        cause: Option<Box<BackupError>>,
    },
}

impl BackupError {
    /// Whether the user cancelled the backup, even if something was left behind.
    pub fn is_cancelled(&self) -> bool {
        match self {
            Self::Cancelled { .. } => true,
            Self::Cleanup {
                cause: Some(cause), ..
            } => cause.is_cancelled(),
            _ => false,
        }
    }
}
