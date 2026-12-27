//! Errors of the restore API (SPEC-13 §4.1).

use std::io;
use std::path::PathBuf;

/// Failure of a restore operation. Never contains the passphrase.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RestoreError {
    /// The OS cannot read the backup: it is not there, or the drive was removed.
    #[error("cannot read the backup {path}: {source}")]
    Io {
        /// The backup.
        path: PathBuf,
        /// The OS error.
        #[source]
        source: io::Error,
    },
    /// The file or folder is something else than a backup of SaveKeeper.
    #[error("{path} is not a backup of SaveKeeper")]
    NotABackup {
        /// The refused path.
        path: PathBuf,
    },
    /// The archive, its encryption or `manifest.json` is damaged.
    #[error("the backup {path} is damaged: {reason}")]
    Damaged {
        /// The backup.
        path: PathBuf,
        /// What is wrong, for the log.
        reason: String,
    },
    /// A newer version of SaveKeeper made the backup (FR-13-01).
    #[error(
        "the backup has the format version {found}, this version of SaveKeeper reads only up to \
         {supported}: update SaveKeeper"
    )]
    NewerSchema {
        /// `schema_version` of the backup.
        found: u64,
        /// The newest version that can be read.
        supported: u32,
    },
    /// The backup is encrypted, and no passphrase was given.
    #[error("the backup is encrypted: a passphrase is needed")]
    PassphraseRequired,
    /// The passphrase does not open the backup (§5).
    #[error("the passphrase does not open the backup")]
    BadPassphrase,
    /// A path in the backup leads out of it or is not one SaveKeeper writes: another
    /// program changed the backup, and nothing of it may be restored (zip-slip, §5).
    #[error("the backup is not safe to restore, it has the path {archive_path:?}")]
    Untrusted {
        /// The path as it is in the backup; do not use it for file access.
        archive_path: String,
    },
    /// The backup does not have a file that its manifest lists (§5).
    #[error("the backup has no file {archive_path:?}")]
    MissingInArchive {
        /// The missing file.
        archive_path: String,
    },
    /// The journal or the report in the data folder cannot be written or read (§4.6).
    #[error("cannot use the restore journal {path}: {source}")]
    Journal {
        /// The file or folder.
        path: PathBuf,
        /// The OS error.
        #[source]
        source: io::Error,
    },
    /// The restore was made on another computer or by another user: its journal says nothing
    /// about the files here.
    #[error("the restore was made on another computer or by another user")]
    OtherComputer,
    /// The user stopped the operation (`PlanOptions::cancel`).
    #[error("cancelled")]
    Cancelled,
}
