//! Public types of the restore plan (SPEC-13 §4.1, §4.2).

use sk_backup::BackupStatus;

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
    /// Its files in the backup are damaged (FR-13-03).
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
    /// The Windows folder, or Program Files without administrator rights (§4.2).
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
}
