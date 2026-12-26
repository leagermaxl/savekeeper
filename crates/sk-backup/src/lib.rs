//! Backup writer: archive, manifest, report, encryption and verification (SPEC-10).

mod archive_path;
mod encrypt;
mod error;
mod estimate;
mod exports;
mod files;
mod lockers;
mod manifest;
mod registry;
mod report;
mod schema;
mod serde_util;
mod session;
mod sink;
mod source;
mod stale;
mod types;
mod verify;

pub use archive_path::is_valid_archive_path;
pub use encrypt::{MAX_WORK_FACTOR, MIN_PASSPHRASE_CHARS};
pub use error::BackupError;
pub use estimate::{counted_findings, estimate, estimate_size};
pub use exports::ExportRunner;
pub use files::RetryOutcome;
pub use lockers::{find_lockers, LockingProcess, RmError};
pub use manifest::{
    BackupManifest, EntryFlag, EntryKind, ErrorCode, ExportFile, ExportStatus, FileAttribute,
    FindingStatus, LockedEntry, LockedProcess, ManifestContainer, ManifestEntry, ManifestError,
    ManifestExport, ManifestFinding, ManifestFindingStats, ManifestTarget, ManifestTotals,
    Verification, VerificationMismatch,
};
pub use schema::manifest_json_schema;
pub use session::{
    abort, begin, default_backup_name, finalize, retry_locked, run_backup, BackupContext,
    BackupSession,
};
/// Backup container format (`config.backup.format`, SPEC-01 §4.8.2).
pub use sk_core::config::BackupFormat;
/// Kind of a locking application, as Restart Manager reports it (SPEC-02 §3.8).
pub use sk_core::win::restart_manager::RmAppType;
pub use stale::{remove_stale_partial, stale_partials, StalePartial};
pub use types::{
    BackupEstimate, BackupOptions, BackupRequest, BackupResult, BackupStatus, BackupTarget,
    EstimateBlocker, EstimateWarning, FsKind, FsLimitSubject, Passphrase, RetryPolicy,
    SizeEstimate,
};
