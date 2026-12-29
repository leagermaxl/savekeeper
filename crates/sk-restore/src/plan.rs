//! The restore plan: what goes where and what is already there (SPEC-13 §4.1, §4.2).

mod build;
pub(crate) mod checked;
pub(crate) mod claims;
pub(crate) mod decide;
pub(crate) mod folders;
pub(crate) mod hash;
pub(crate) mod registry;
pub(crate) mod system;
mod types;
mod unsaved;
mod verify;

use std::path::PathBuf;

use sk_backup::BackupStatus;
use sk_core::env::Environment;
use sk_core::model::FindingId;

use crate::{OpenedBackup, RestoreError};

pub(crate) use build::MAX_NAMES;
pub(crate) use hash::HashCache;
pub(crate) use types::Step;
pub use types::{
    ActionCount, Conflict, ConflictKind, ConflictStrategy, DamagedList, EntryProblem, FailedEntry,
    FileAction, ManualProgram, PlanActionsSummary, PlanOptions, PlanTotals, PlannedDrivers,
    PlannedFinding, PlannedProgram, PlannedRegistry, PlannedWifi, ProgramsPlan, RestorePlan,
};
pub use unsaved::{UnsavedExport, UnsavedReason};

/// Plans the restore of a backup to this computer. Only reads: nothing is created or changed
/// (FR-13-04).
///
/// `env` has `launchers` (SPEC-05) and `installed_programs` (`sk_system::enrich`) filled and
/// `running_processes` as they are now. Files that
/// exist here with the size of the saved one are read to compare the hashes, so this may take
/// long: do not call it on a UI thread, and use [`PlanOptions::cancel`] to stop it. A second
/// plan for the same [`OpenedBackup`] does not read files again that did not change.
pub fn plan(
    backup: &OpenedBackup,
    env: &Environment,
    opts: &PlanOptions,
) -> Result<RestorePlan, RestoreError> {
    build::plan(backup, env, opts, &sk_core::fs::volume_info)
}

/// Whether and why a finding can go back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanStatus {
    /// It has a place on this computer.
    Ready,
    /// It has none; the user may choose a folder (`PlanOptions::alt_roots`).
    Unresolved {
        /// What is missing.
        reason: UnresolvedReason,
    },
    /// Files of it are damaged or missing in the backup ([`PlannedFinding::failed`],
    /// FR-13-03), or its registry file is, which is always checked. The others can be restored.
    Corrupted,
    /// It must not be restored there.
    Blocked {
        /// Why not.
        reason: BlockReason,
    },
}

/// What a finding misses on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnresolvedReason {
    /// The program or game is not installed; its name.
    ProgramMissing {
        /// Name to show.
        app: String,
    },
    /// There is no drive with this letter.
    DriveMissing {
        /// Drive letter, uppercase.
        letter: char,
    },
    /// OneDrive is not set up.
    OneDriveMissing,
    /// Anything else: no such folder here, a network folder of the other computer, or a
    /// template that SaveKeeper does not write.
    UnknownPlace,
}

/// Why nothing may be written to a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockReason {
    /// The Windows folder, or Program Files without administrator rights (§4.2). Of the
    /// registry: policies, and a finding that has the whole hive (§4.4).
    ProtectedLocation,
    /// A registry hive other than `HKEY_CURRENT_USER` (§4.4).
    ForeignHive,
    /// The path cannot be used: too long, the disk cannot tell where it leads, or the
    /// chosen folder is not an absolute path.
    InvalidPath,
}

/// What the user should know about the whole backup before the restore (§4.1, §4.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanWarning {
    /// `status` of the backup is not `complete` (FR-13-02).
    IncompleteBackup {
        /// The status.
        status: BackupStatus,
    },
    /// The backup is from a computer with this name.
    DifferentMachine {
        /// `machine_name` of the backup.
        name: String,
    },
    /// The profile folder had another name; the paths follow the new one.
    DifferentUser {
        /// Name of the old profile folder.
        old: String,
        /// Name of the profile folder here.
        new: String,
    },
    /// Folders were in OneDrive, and it is not set up here.
    OneDriveMissing,
    /// Folders that were outside OneDrive are in it here: restored files get uploaded.
    OneDriveNew,
    /// The Steam account of the backup was never used here; its files go to another one.
    SteamAccountChanged {
        /// id3 of the account in the backup.
        from: String,
        /// id3 of the account here.
        to: String,
    },
    /// A drive that findings go to is missing or is another disk now.
    DifferentDriveLetter {
        /// The letter in the backup.
        letter: char,
        /// The letter of the same volume here, if it is connected.
        now: Option<char>,
    },
    /// Files of a program that is running (FR-13-14).
    RunningApp {
        /// Name to show.
        app: String,
        /// Its running processes, lowercase names of the executables.
        processes: Vec<String>,
        /// Findings of the program that have something to restore.
        findings: Vec<FindingId>,
    },
    /// These findings have registry keys whose values Windows may run as commands: autostart, or
    /// what opens a file or a link.
    StartsPrograms {
        /// The findings.
        findings: Vec<FindingId>,
    },
    /// The files do not fit on a volume.
    InsufficientSpace {
        /// Mount point of the volume: `D:\`, a folder or a network share.
        volume: PathBuf,
        /// Bytes that are missing.
        missing: u64,
    },
}

#[cfg(test)]
pub(crate) mod tests;
