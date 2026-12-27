//! What a restore has done (SPEC-13 §4.6): `restores/<restore_id>.json` in the data folder.

use serde::{Deserialize, Serialize};
use sk_backup::LockedProcess;
use sk_core::env::Environment;
use sk_core::model::FindingId;
use time::OffsetDateTime;
use uuid::Uuid;

use super::rollback::RollbackSummary;
use crate::plan::{BlockReason, EntryProblem};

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
    /// `files.not_tried` together, and the same of `registry`, with `files` = 0.
    pub not_restored: Vec<NotRestored>,
    /// The first [`RestoreReport::SHOWN`] files of `files.failed` and keys of
    /// `registry.failed`; the journal has all.
    pub errors: Vec<RestoreIssue>,
    /// The first [`RestoreReport::SHOWN`] links: they are only listed (§4.3).
    pub links: Vec<SkippedLink>,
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
    /// `reg.exe` cannot be started: it is missing or blocked.
    RegistryToolMissing,
    /// `reg.exe` has failed; a part of the values may be set.
    RegistryImportFailed,
    /// `reg.exe` did not end in time; a part of the values may be set.
    RegistryTimeout,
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
    /// Number of files; 0 for a registry key.
    pub files: u64,
    /// Names of the programs to close, sorted.
    pub processes: Vec<String>,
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
