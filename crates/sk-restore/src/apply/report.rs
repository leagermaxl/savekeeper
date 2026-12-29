//! What a restore has done (SPEC-13 §4.6): `restores/<restore_id>.json` in the data folder.

use serde::{Deserialize, Serialize};
use sk_backup::LockedProcess;
use sk_core::env::Environment;
use sk_core::model::FindingId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::rollback::RollbackSummary;
use super::system::results::{DriversResult, ProgramResult, WifiResult};
use crate::plan::{BlockReason, EntryProblem, ManualProgram, UnsavedReason};

/// Result of [`apply`](crate::apply). Folders of the user in paths are tokens
/// (`{DOCUMENTS}\…`); the journal has the absolute ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RestoreReport {
    /// Identifier of this restore, the name of its files in `restores/`.
    pub restore_id: Uuid,
    /// The backup.
    pub backup_id: Uuid,
    /// Tag of this computer and user (`Environment::owner_tag`).
    pub owner: Option<String>,
    /// Hash of the names of the computer and the user: they are compared if the SID is not
    /// known. `None` if a name was not known either.
    #[serde(default)]
    pub owner_names: Option<String>,
    /// How it ended.
    pub status: RestoreStatus,
    /// Start.
    #[serde(with = "time::serde::rfc3339")]
    pub started_at: OffsetDateTime,
    /// End; `None` while it runs, and after a crash.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    /// Results of the steps.
    pub steps: StepResults,
    /// Numbers of files.
    pub files: FileCounts,
    /// Numbers of registry keys.
    #[serde(default)]
    pub registry: RegistryCounts,
    /// The journal, relative to the data folder: `restores/<restore_id>.jsonl`.
    pub journal_path: String,
    /// Folders with the replaced files, one for each volume that has some.
    pub restore_backup_dirs: Vec<String>,
    /// What is not restored, by finding and reason; complete: `files.failed` and
    /// `files.not_tried` together, and the same of `registry`, `programs`, `wifi` and
    /// `drivers`, with `files` = 0.
    pub not_restored: Vec<NotRestored>,
    /// The first [`RestoreReport::SHOWN`] errors: files of `files.failed`, which are all in the
    /// journal, keys of `registry.failed`, programs, networks and drivers.
    pub errors: Vec<RestoreIssue>,
    /// The first [`RestoreReport::SHOWN`] links: they are only listed (§4.3).
    pub links: Vec<SkippedLink>,
    /// The selected programs, in the order of the plan.
    #[serde(default)]
    pub programs: Vec<ProgramResult>,
    /// Programs that the user has to install, if the step `programs` was requested.
    #[serde(default)]
    pub programs_manual: Vec<ManualProgram>,
    /// The selected Wi-Fi networks, in the order of the plan.
    #[serde(default)]
    pub wifi: Vec<WifiResult>,
    /// The drivers that Windows got, or may have got before an error; `None` if it got none:
    /// all are damaged, or the administrator rights were refused.
    #[serde(default)]
    pub drivers: Option<DriversResult>,
    /// Drivers work only after a restart of the computer.
    #[serde(default)]
    pub reboot_required: bool,
    /// Why the restore has the status [`RestoreStatus::Interrupted`].
    pub interrupted_by: Option<RestoreIssue>,
    /// The rollback; `None` if there was none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollback: Option<RollbackSummary>,
    /// The rollback of the registry; `None` if there was none. `deleted` is always 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registry_rollback: Option<RollbackSummary>,
    /// The keys that this rollback has left because they were changed after the restore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub registry_kept_changed: Vec<String>,
}

impl RestoreReport {
    /// Longest list of files in a report.
    pub const SHOWN: usize = 1000;

    /// Notes that something of a finding that is not a file is not restored.
    pub(super) fn add_not_restored(&mut self, id: &FindingId, code: RestoreErrorCode) {
        let mut all = self.not_restored.iter();
        if all.any(|other| other.finding_id == *id && other.code == code) {
            return;
        }
        self.not_restored.push(NotRestored {
            finding_id: id.clone(),
            code,
            files: 0,
            processes: Vec::new(),
            not_saved_reason: None,
        });
        self.sort_not_restored();
    }

    /// Notes an export that the backup was made without.
    pub(super) fn add_not_saved(&mut self, id: &FindingId, reason: UnsavedReason) {
        let code = RestoreErrorCode::NotSaved;
        self.add_not_restored(id, code);
        for noted in &mut self.not_restored {
            if noted.finding_id == *id && noted.code == code {
                noted.not_saved_reason = Some(reason);
            }
        }
        self.add_error(RestoreIssue {
            code,
            finding_id: Some(id.clone()),
            entry: None,
            target: None,
            message: reason.message().to_owned(),
            processes: Vec::new(),
            not_saved_reason: Some(reason),
        });
    }

    pub(super) fn sort_not_restored(&mut self) {
        self.not_restored.sort_by(|a, b| {
            let key = |n: &NotRestored| (n.finding_id.clone(), n.code);
            key(a).cmp(&key(b))
        });
    }

    pub(super) fn add_error(&mut self, issue: RestoreIssue) {
        if self.errors.len() < Self::SHOWN {
            self.errors.push(issue);
        }
    }

    /// Whether the restore was made on this computer by this user.
    pub(super) fn is_of(&self, env: &Environment) -> bool {
        match (&self.owner, env.owner_tag()) {
            (Some(owner), Some(now)) => *owner == now,
            _ => self.owner_names.is_some() && self.owner_names == names_tag(env),
        }
    }
}

/// Tag of the names of the computer and the user, made like `Environment::owner_tag`.
/// `None` if one of them is not known: an empty name is the same everywhere.
pub(super) fn names_tag(env: &Environment) -> Option<String> {
    let (computer, user) = (&env.machine_name, &env.user_name);
    if computer.trim().is_empty() || user.trim().is_empty() {
        return None;
    }
    let text = format!("savekeeper-owner-names-v1\n{computer}\n{user}");
    let mut tag = blake3::hash(text.as_bytes()).to_hex().to_string();
    tag.truncate(16);
    Some(tag)
}

/// How a restore ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreStatus {
    /// It runs, or the program ended in the middle of it.
    Running,
    /// Everything was tried; see [`RestoreReport::not_restored`].
    Finished,
    /// The user stopped it.
    Cancelled,
    /// It could not go on: the backup is gone, or the journal cannot be written.
    Interrupted,
}

/// Results of the steps (FR-13-13).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct StepResults {
    /// Programs with winget.
    pub programs: StepStatus,
    /// Files.
    pub files: StepStatus,
    /// Registry keys.
    pub registry: StepStatus,
    /// Wi-Fi profiles.
    pub wifi: StepStatus,
    /// Drivers.
    pub drivers: StepStatus,
}

/// Result of a step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum StepStatus {
    /// It was not requested.
    #[default]
    Skipped,
    /// It was requested, but nothing of it was done.
    NotRun,
    /// It has run to its end; single files may have failed.
    Done,
    /// The user stopped it.
    Cancelled,
    /// It could not go on.
    Failed,
    /// This computer has nothing to do it with: no winget, no Wi-Fi.
    Unavailable,
    /// The user did not allow it, or may not (UAC).
    ElevationDenied,
    /// The backup has nothing for it, because it was made without
    /// ([`RestoreErrorCode::NotSaved`]).
    NotSaved,
}

/// Numbers of files, with empty folders.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct FileCounts {
    /// Written where nothing was.
    pub created: u64,
    /// Replaced an existing file, which is kept.
    pub overwritten: u64,
    /// Written under another name.
    pub renamed: u64,
    /// Something else is there and stays.
    pub skipped: u64,
    /// The same content was there.
    pub identical: u64,
    /// They could not be restored.
    pub failed: u64,
    /// Nothing was tried: the finding has no place here or is blocked, or the restore ended
    /// before. Files that would not have been written are not counted after a stop.
    pub not_tried: u64,
    /// Links, only listed.
    pub links: u64,
    /// Bytes of the written files.
    pub written_bytes: u64,
    /// Written files that could not get their times or attributes.
    pub without_metadata: u64,
}

/// Numbers of registry findings: a key, maybe with its subkeys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RegistryCounts {
    /// Their values are set.
    pub imported: u64,
    /// The same values were there.
    pub identical: u64,
    /// They could not be restored.
    pub failed: u64,
    /// Nothing was tried: the key is blocked, or the restore ended before.
    pub not_tried: u64,
}

impl RegistryCounts {
    pub(super) fn tried(&self) -> u64 {
        self.imported + self.identical + self.failed
    }
}

/// Why something is not restored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum RestoreErrorCode {
    /// The content in the backup is damaged.
    Corrupted,
    /// The backup does not have the file.
    MissingInArchive,
    /// The backup was made without it, or with a part of it (`RestorePlan::unsaved`).
    NotSaved,
    /// Nothing may be written there.
    ProtectedLocation,
    /// A registry hive other than `HKEY_CURRENT_USER`.
    ForeignHive,
    /// The path cannot be used.
    InvalidPath,
    /// The finding has no place on this computer (`PlanStatus::Unresolved`).
    Unresolved,
    /// The user stopped the restore before.
    Cancelled,
    /// Another program holds the file.
    Locked,
    /// The program of the finding is running (FR-13-14).
    AppRunning,
    /// Access is denied.
    AccessDenied,
    /// The volume is full.
    InsufficientSpace,
    /// The old file, or the old values of a registry key, could not be saved, so nothing was
    /// replaced (§4.3, §4.4).
    BackupCopyFailed,
    /// The old file is saved, but neither the new one could take its place nor the old one
    /// return there. The journal has the path of the old one.
    OldFileMoved,
    /// Rollback: the saved old file is not there any more, so the restored one stays.
    OldFileMissing,
    /// Rollback: the file is only in the cloud, so it cannot be compared without a download.
    CloudOnly,
    /// A policy of this computer forbids changes of the registry with `reg.exe`.
    RegistryDisabled,
    /// There is no `reg.exe`.
    RegistryToolMissing,
    /// `reg.exe` has failed; a part of the values may be set.
    RegistryImportFailed,
    /// `reg.exe` did not end in time; a part of the values may be set.
    RegistryTimeout,
    /// winget is not installed.
    WingetMissing,
    /// winget is older than 1.4.
    WingetOutdated,
    /// winget does not tell which programs are here, so none is installed: it could replace one.
    InstalledListFailed,
    /// winget did not install the program.
    ProgramInstallFailed,
    /// There is no Wi-Fi adapter, or the WLAN service does not run.
    WifiUnavailable,
    /// `netsh` did not add the network.
    WifiAddFailed,
    /// `pnputil` has failed; a part of the drivers may be installed.
    DriverInstallFailed,
    /// The user did not allow the administrator rights, or cannot have them.
    ElevationDenied,
    /// A program of the system did not end in time; a part of its work may be done.
    ToolTimeout,
    /// A program of the system cannot be started.
    ToolMissing,
    /// A temporary copy of a file from the backup could not be deleted; it is in
    /// `restores/<restore_id>/work`.
    TempNotRemoved,
    /// The backup cannot be read any more: its drive was removed.
    BackupUnavailable,
    /// The journal cannot be written, or a record in it is not one that a restore writes.
    JournalFailed,
    /// Any other error of the OS.
    Io,
}

impl From<BlockReason> for RestoreErrorCode {
    fn from(reason: BlockReason) -> Self {
        match reason {
            BlockReason::ProtectedLocation => Self::ProtectedLocation,
            BlockReason::ForeignHive => Self::ForeignHive,
            BlockReason::InvalidPath => Self::InvalidPath,
        }
    }
}

impl From<EntryProblem> for RestoreErrorCode {
    fn from(problem: EntryProblem) -> Self {
        match problem {
            EntryProblem::Corrupted => Self::Corrupted,
            EntryProblem::MissingInArchive => Self::MissingInArchive,
            EntryProblem::Blocked(reason) => reason.into(),
        }
    }
}

/// Files of a finding that are not restored for the same reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct NotRestored {
    /// The finding.
    pub finding_id: FindingId,
    /// The reason.
    pub code: RestoreErrorCode,
    /// Number of files; 0 for anything else.
    pub files: u64,
    /// Names of the programs to close, sorted.
    pub processes: Vec<String>,
    /// Why the backup does not have it, if `code` is [`RestoreErrorCode::NotSaved`].
    /// [`UnsavedReason::Unavailable`] is not an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_saved_reason: Option<UnsavedReason>,
}

/// One thing that went wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RestoreIssue {
    /// What it is.
    pub code: RestoreErrorCode,
    /// The finding, if it concerns one.
    pub finding_id: Option<FindingId>,
    /// `archive_path` of the file.
    pub entry: Option<String>,
    /// Its place on this computer.
    pub target: Option<String>,
    /// Message of the OS, without personal data; empty if `code` says everything.
    pub message: String,
    /// Processes that hold the file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub processes: Vec<LockedProcess>,
    /// As in [`NotRestored::not_saved_reason`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_saved_reason: Option<UnsavedReason>,
}

/// A link of the backup. It is not made again (§4.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct SkippedLink {
    /// The finding.
    pub finding_id: FindingId,
    /// Where the link would be.
    pub target: String,
    /// Where it led.
    pub link_target: Option<String>,
}
