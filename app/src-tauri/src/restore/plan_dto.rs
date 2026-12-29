//! The plan as the page gets it (SPEC-13 §4.7, step 2). [`super::planning`] makes it.

use serde::Serialize;
use sk_backup::{BackupStatus, FindingStatus};
use sk_core::model::{Category, FindingId};
use sk_restore::ActionCount;
use specta::Type;

use super::options::RestoreStrategyDto;
use super::tools::WingetState;

/// What a restore would do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestorePlanDto {
    /// Files and registry keys, in the order of the backup; also the ones the user does not
    /// want.
    pub findings: Vec<RestoreFindingDto>,
    /// The programs, if the backup has a list of them.
    pub programs: Option<RestoreProgramsDto>,
    /// The Wi-Fi networks, if the backup has some.
    pub wifi: Option<RestoreWifiDto>,
    /// The drivers, if the backup has some.
    pub drivers: Option<RestoreDriversDto>,
    /// Programs, Wi-Fi networks and drivers that the backup was made without.
    pub unsaved: Vec<RestoreUnsavedDto>,
    /// What SaveKeeper does not restore: its files in the backup are for the user.
    pub by_hand: Vec<RestoreByHandDto>,
    /// Sums over the selected findings.
    pub totals: RestoreTotalsDto,
    /// What the user should know; of the findings only the selected ones count.
    pub warnings: Vec<RestoreWarningDto>,
}

/// A finding with files, or a registry key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreFindingDto {
    /// The finding.
    pub id: FindingId,
    /// Name to show, from the backup.
    pub title: String,
    /// Its place in the tree.
    pub category: Category,
    /// The game or program it belongs to.
    pub app: Option<String>,
    /// Bytes in the backup.
    pub size: u64,
    /// How it was saved: with `partial` something is missing in the backup.
    pub saved: FindingStatus,
    /// Whether it can go back.
    pub status: RestoreStatusDto,
    /// It has something that can go back. Otherwise its checkbox is off.
    pub restorable: bool,
    /// It is `restorable` and the user wants it.
    pub selected: bool,
    /// The folder that gets the files.
    pub target: Option<String>,
    /// What to offer in the dialog instead of the former folder.
    pub suggested: Option<String>,
    /// It is a registry key: it has neither files nor a folder that could be another one.
    pub is_registry: bool,
    /// The key, if it can go back. It has no files, so all `actions` are 0.
    pub registry: Option<RestoreRegistryDto>,
    /// The strategy in force for it.
    pub strategy: RestoreStrategyDto,
    /// Numbers of files.
    pub actions: RestoreActionsDto,
    /// Files with a different one in their place; the whole list is `restore_conflicts`, where
    /// the identical ones follow them.
    pub conflicts: u32,
}

/// A registry key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreRegistryDto {
    /// `HKCU\Software\…`.
    pub key: String,
    /// It exists. Its values that the backup has too are replaced, and the old ones are kept.
    pub exists: bool,
}

/// Whether a finding can go back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RestoreStatusDto {
    /// It has a place.
    Ready,
    /// It has none; the user may pick a folder.
    Unresolved {
        /// What is missing.
        reason: RestoreUnresolvedDto,
    },
    /// Damaged in the backup: `actions.failed` files, or the whole registry key.
    Corrupted,
    /// It must not go there.
    Blocked {
        /// Why not.
        reason: RestoreBlockDto,
    },
}

/// What a finding misses on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RestoreUnresolvedDto {
    /// The program or game.
    ProgramMissing {
        /// Its name.
        app: String,
    },
    /// The drive.
    DriveMissing {
        /// Its letter.
        letter: String,
    },
    /// OneDrive.
    OneDriveMissing,
    /// Something else.
    UnknownPlace,
}

/// Why nothing may be written to a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RestoreBlockDto {
    /// A folder or a registry key of the system.
    ProtectedLocation,
    /// A registry key of another user or of the computer.
    ForeignHive,
    /// The path cannot be used.
    InvalidPath,
}

/// Files, with empty folders, and their size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Type)]
pub struct RestoreCountDto {
    /// Number.
    pub files: u64,
    /// Bytes.
    pub bytes: u64,
}

impl From<ActionCount> for RestoreCountDto {
    fn from(ActionCount { files, bytes }: ActionCount) -> Self {
        Self { files, bytes }
    }
}

/// Numbers of files by what happens to them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Type)]
pub struct RestoreActionsDto {
    /// Nothing is in their place.
    pub create: RestoreCountDto,
    /// They replace a file, which is kept.
    pub overwrite: RestoreCountDto,
    /// They get another name beside the file that is there.
    pub rename: RestoreCountDto,
    /// What is there stays.
    pub skip: RestoreCountDto,
    /// They are there already.
    pub identical: RestoreCountDto,
    /// They cannot be restored.
    pub failed: RestoreCountDto,
    /// Links: they are not restored.
    pub links: u64,
}

/// Sums over the selected findings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Type)]
pub struct RestoreTotalsDto {
    /// Findings with something to write.
    pub findings: u32,
    /// Files to write.
    pub files: u64,
    /// Bytes to write.
    pub bytes: u64,
    /// Files that get replaced: with more than 0 the user is asked.
    pub replaced: u64,
    /// Where the replaced ones are kept, a folder on every drive that has some.
    pub old_files: Vec<String>,
}

/// The programs of the backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreProgramsDto {
    /// What winget can install.
    pub packages: Vec<RestorePackageDto>,
    /// What the user has to install.
    pub manual: Vec<ManualProgramDto>,
    /// The list of packages in the backup is damaged: `packages` is empty.
    pub damaged: bool,
    /// The other list is damaged: `manual` is not complete.
    pub manual_damaged: bool,
    /// Whether this computer has winget; `None` if there is nothing to install.
    pub winget: Option<WingetState>,
}

/// A program that winget can install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestorePackageDto {
    /// `PackageIdentifier`, for `restore_install_programs`. There is no other name.
    pub id: String,
    /// It seems to be installed.
    pub installed: bool,
}

/// A program that the user has to install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ManualProgramDto {
    /// Its name.
    pub name: String,
    /// Who made it.
    pub publisher: Option<String>,
    /// The version that was installed.
    pub version: Option<String>,
}

/// The Wi-Fi networks of the backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreWifiDto {
    /// The networks.
    pub networks: Vec<RestoreNetworkDto>,
    /// Whether this computer has a Wi-Fi adapter; `None` if Windows does not tell.
    pub adapter: Option<bool>,
}

/// A Wi-Fi network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreNetworkDto {
    /// Its name; of the file if the profile is damaged.
    pub name: String,
    /// It is known here and stays as it is.
    pub exists: bool,
    /// The profile is damaged, the network cannot be added.
    pub damaged: bool,
}

/// The drivers of the backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreDriversDto {
    /// Number of drivers.
    pub packages: u64,
    /// Bytes.
    pub bytes: u64,
}

/// Something the backup was made without.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreUnsavedDto {
    /// `winget`, `programs`, `wifi` or `drivers`.
    pub exporter_id: String,
    /// Why.
    pub reason: RestoreUnsavedReason,
}

/// Why something is not in the backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RestoreUnsavedReason {
    /// It could not be saved.
    Failed,
    /// The administrator rights were refused then.
    ElevationDenied,
    /// The other computer had nothing to save. Not an error.
    Unavailable,
    /// Only a part is saved, or the backup was stopped before.
    Incomplete,
}

/// Something the user has to restore: `hosts`, fonts, environment variables.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreByHandDto {
    /// Name to show, from the backup.
    pub title: String,
    /// `system/<exporter>` in the backup; `None` if nothing of it is there.
    pub folder: Option<String>,
    /// Why it is not there, or only a part of it; `None` if all of it is.
    pub problem: Option<RestoreUnsavedReason>,
}

/// What the user should know before the restore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RestoreWarningDto {
    /// The backup is not complete.
    IncompleteBackup {
        /// Its status.
        status: BackupStatus,
    },
    /// It is from another computer.
    DifferentMachine {
        /// The name of that one.
        machine: String,
    },
    /// The folder of the profile had another name.
    DifferentUser {
        /// The name then.
        old: String,
        /// The name now.
        new: String,
    },
    /// Folders were in OneDrive, which is not set up here.
    OneDriveMissing,
    /// Folders are in OneDrive now.
    OneDriveNew,
    /// Files go to another Steam account.
    SteamAccountChanged {
        /// The account in the backup.
        from: String,
        /// The account here.
        to: String,
    },
    /// A drive is missing or is another one.
    DifferentDriveLetter {
        /// Its letter in the backup, without a colon.
        drive: String,
        /// The letter of the same drive now, if it is connected.
        now: Option<String>,
    },
    /// A program is running: «Close …».
    RunningApp {
        /// Its name.
        app: String,
        /// Its findings.
        findings: Vec<FindingId>,
    },
    /// Settings that Windows may run as commands.
    StartsPrograms {
        /// The findings.
        findings: Vec<FindingId>,
    },
    /// The files do not fit: nothing may be restored until fewer are selected.
    InsufficientSpace {
        /// Its letter without a colon; a folder or a network share if it has none.
        drive: String,
        /// Bytes that are missing.
        missing: u64,
    },
}
