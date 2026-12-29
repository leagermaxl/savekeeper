//! Public types of `plan()` (SPEC-13 §4.1).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sk_backup::ManifestEntry;
use sk_core::model::{Category, FindingId};
use sk_core::CancellationToken;
use sk_system::PackageId;
use time::OffsetDateTime;

use super::{PlanStatus, PlanWarning, UnsavedExport};
use crate::mapping::target;
use crate::OpenedBackup;

/// What to plan. Identifiers that are not in the backup have no effect.
#[derive(Debug, Clone, Default)]
pub struct PlanOptions {
    /// Findings to restore; `None` means all.
    pub selection: Option<BTreeSet<FindingId>>,
    /// What to do with files that exist and are different.
    pub default_strategy: ConflictStrategy,
    /// Another strategy for some findings.
    pub overrides: BTreeMap<FindingId, ConflictStrategy>,
    /// Folders the user has chosen; they win over the places of the backup.
    pub alt_roots: BTreeMap<FindingId, PathBuf>,
    /// Read every selected file in the backup and compare it with its hash (FR-13-03).
    pub verify_hashes: bool,
    /// Stops the planning with [`RestoreError::Cancelled`](crate::RestoreError::Cancelled).
    pub cancel: CancellationToken,
}

/// What to do with a file that exists and is different (FR-13-07).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ConflictStrategy {
    /// Leave it.
    #[default]
    Skip,
    /// Replace it and keep the old one in `.savekeeper-restore-backup`.
    Overwrite,
    /// Restore as `name (restored).ext`.
    Rename,
    /// [`Overwrite`](Self::Overwrite) if the file in the backup is newer, else
    /// [`Skip`](Self::Skip).
    NewerWins,
}

/// What a restore would do.
#[derive(Debug, Clone)]
pub struct RestorePlan {
    /// The selected findings, in the order of the backup.
    pub findings: Vec<PlannedFinding>,
    /// Programs to install with winget, if the backup has a list.
    pub programs: Option<ProgramsPlan>,
    /// Wi-Fi profiles.
    pub wifi: Vec<PlannedWifi>,
    /// Drivers, if the backup has them.
    pub drivers: Option<PlannedDrivers>,
    /// Programs, Wi-Fi profiles and drivers that the backup was made without. The restore
    /// reports them.
    pub unsaved: Vec<UnsavedExport>,
    /// Sums over all findings.
    pub totals: PlanTotals,
    /// What the user should know before.
    pub warnings: Vec<PlanWarning>,
}

/// What happens to one finding.
#[derive(Debug, Clone)]
pub struct PlannedFinding {
    /// Its identifier.
    pub id: FindingId,
    /// Name to show.
    pub title: String,
    /// Its category.
    pub category: Category,
    /// Whether it can go back.
    pub status: PlanStatus,
    /// The folder that gets the files.
    pub target_root: Option<PathBuf>,
    /// What to offer instead of the former folder (§4.2).
    pub suggested_root: Option<PathBuf>,
    /// The registry key that gets the values, if this is a registry finding that was saved.
    /// `strategy` has no effect on it.
    pub registry: Option<PlannedRegistry>,
    /// What to do with files that exist and are different.
    pub strategy: ConflictStrategy,
    /// Numbers of files by action. A finding that has no place, or must not be restored,
    /// has only `failed`: the files that `verify_hashes` has found damaged.
    pub actions: PlanActionsSummary,
    /// The first [`PlannedFinding::SHOWN`] of [`RestorePlan::plan_conflicts`].
    pub conflicts: Vec<Conflict>,
    /// The first [`PlannedFinding::SHOWN`] files that cannot be restored; their number is
    /// `actions.failed`.
    pub failed: Vec<FailedEntry>,
    /// Every file and empty folder of the finding, in the order of the backup.
    pub(crate) entries: Vec<PlannedEntry>,
}

/// A registry key to restore.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedRegistry {
    /// `HKCU\Software\…`.
    pub key: String,
    /// It exists here. Its values that the backup has too are replaced, others stay (§4.4).
    pub exists: bool,
}

/// One file or empty folder.
#[derive(Debug, Clone)]
pub(crate) struct PlannedEntry {
    /// Its index in `manifest.entries`.
    pub index: usize,
    pub result: Result<Step, EntryProblem>,
}

/// What to do with a file or an empty folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    pub action: FileAction,
    /// What is in its place, with its modification time.
    pub conflict: Option<(ConflictKind, Option<OffsetDateTime>)>,
}

/// A file that has something in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    /// `archive_path` of the file.
    pub entry: String,
    /// Its place on this computer.
    pub target: PathBuf,
    /// What is there.
    pub kind: ConflictKind,
    /// What happens to it.
    pub resolution: FileAction,
    /// Modification time of the file in the backup.
    pub saved_mtime: Option<OffsetDateTime>,
    /// Modification time of the file that is there.
    pub existing_mtime: Option<OffsetDateTime>,
}

/// What is in the place of a file (FR-13-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConflictKind {
    /// The same content.
    Identical,
    /// A file that is newer, as old as the saved one (to 2 s, as FAT keeps it), or it cannot
    /// be told.
    TargetNewer,
    /// An older file.
    TargetOlder,
    /// A folder or a link in the place of a file, or a file in the place of a folder.
    TypeMismatch,
}

/// What a restore does with a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAction {
    /// Write it, there is nothing.
    Create,
    /// Replace the file that is there.
    Overwrite,
    /// Write it to this path.
    Rename(PathBuf),
    /// Leave what is there.
    Skip,
    /// The same content is there.
    SkipIdentical,
}

/// Why a file cannot be restored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryProblem {
    /// Its content in the backup is damaged; known only after `verify_hashes`.
    Corrupted,
    /// The backup does not have it; known only after `verify_hashes`.
    MissingInArchive,
    /// Nothing may be written there.
    Blocked(super::BlockReason),
}

/// A file that cannot be restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedEntry {
    /// `archive_path` of the file.
    pub entry: String,
    /// Why not.
    pub problem: EntryProblem,
}

/// Number of files, with empty folders, and their size.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ActionCount {
    /// Files and empty folders.
    pub files: u64,
    /// Bytes.
    pub bytes: u64,
}

/// Numbers of files by action.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlanActionsSummary {
    /// [`FileAction::Create`].
    pub create: ActionCount,
    /// [`FileAction::Overwrite`].
    pub overwrite: ActionCount,
    /// [`FileAction::Rename`].
    pub rename: ActionCount,
    /// [`FileAction::Skip`].
    pub skip: ActionCount,
    /// [`FileAction::SkipIdentical`].
    pub identical: ActionCount,
    /// Files with an [`EntryProblem`].
    pub failed: ActionCount,
    /// Links: they are not restored, only listed in the report (§4.3).
    pub links: u64,
}

/// Sums over all findings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlanTotals {
    /// Findings that have files to write.
    pub findings: u64,
    /// Files by action.
    pub actions: PlanActionsSummary,
}

/// The list of programs of `system/winget/winget.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramsPlan {
    /// Finding of the list.
    pub finding: FindingId,
    /// Path of the list in the backup.
    pub archive_path: String,
    /// Its programs, without repeated ones; empty if the list is damaged or not saved.
    pub packages: Vec<PlannedProgram>,
    /// Programs that winget cannot install: the ones of `programs.csv` that have no package and
    /// are not here, and packages of an unknown source.
    pub manual: Vec<ManualProgram>,
    /// Lists in the backup that cannot be used. The restore reports them, and without the list
    /// of packages its step fails.
    pub damaged: Vec<DamagedList>,
}

/// A list of programs that cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamagedList {
    /// Finding of the list; its status is [`PlanStatus::Corrupted`].
    pub finding: FindingId,
    /// Its path in the backup.
    pub archive_path: String,
    /// Why.
    pub problem: EntryProblem,
    /// It is the list of packages. Otherwise it is `programs.csv`, and
    /// [`ProgramsPlan::manual`] is not complete.
    pub has_packages: bool,
}

/// A program that winget can install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedProgram {
    /// The package.
    pub package: PackageId,
    /// It seems to be installed, by its name in `Environment::installed_programs`. The restore
    /// asks winget.
    pub installed: bool,
    /// Whether the restore installs it. The caller may change this; at first, everything that is
    /// not `installed`.
    pub selected: bool,
}

/// A program that the user has to install.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ManualProgram {
    /// Its name, or the identifier of a package.
    pub name: String,
    /// Its publisher.
    pub publisher: Option<String>,
    /// The version that was installed.
    pub version: Option<String>,
}

/// A Wi-Fi profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedWifi {
    /// Finding of the profiles.
    pub finding: FindingId,
    /// Path of the profile in the backup.
    pub archive_path: String,
    /// Name of its file without `.xml`: `Wi-Fi-HomeNet`.
    pub name: String,
    /// Name of the network: `HomeNet`. `None` if the profile is damaged, so it cannot be
    /// restored.
    pub network: Option<String>,
    /// There is a network with this name. It stays as it is: the profile in the backup may have
    /// no password.
    pub exists: bool,
    /// Whether the restore adds it. The caller may change this; at first always `true`.
    pub selected: bool,
}

/// Drivers in the backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedDrivers {
    /// Finding of the drivers.
    pub finding: FindingId,
    /// Number of driver packages (`.inf` files).
    pub packages: u64,
    /// All their files.
    pub files: ActionCount,
}

impl ActionCount {
    pub(super) fn add(&mut self, bytes: u64) {
        self.merge(Self { files: 1, bytes });
    }

    fn merge(&mut self, other: Self) {
        self.files += other.files;
        // Sizes in a forged manifest may be anything.
        self.bytes = self.bytes.saturating_add(other.bytes);
    }
}

impl PlanActionsSummary {
    /// The files that get written: created, replaced and renamed ones.
    pub fn written(&self) -> ActionCount {
        let mut sum = self.create;
        sum.merge(self.overwrite);
        sum.merge(self.rename);
        sum
    }

    pub(super) fn add(&mut self, result: &Result<Step, EntryProblem>, bytes: u64) {
        let count = match result.as_ref().map(|step| &step.action) {
            Ok(FileAction::Create) => &mut self.create,
            Ok(FileAction::Overwrite) => &mut self.overwrite,
            Ok(FileAction::Rename(_)) => &mut self.rename,
            Ok(FileAction::Skip) => &mut self.skip,
            Ok(FileAction::SkipIdentical) => &mut self.identical,
            Err(_) => &mut self.failed,
        };
        count.add(bytes);
    }

    pub(super) fn merge(&mut self, other: &Self) {
        self.create.merge(other.create);
        self.overwrite.merge(other.overwrite);
        self.rename.merge(other.rename);
        self.skip.merge(other.skip);
        self.identical.merge(other.identical);
        self.failed.merge(other.failed);
        self.links += other.links;
    }
}

impl PlannedFinding {
    /// Longest list of conflicts or failed files in a plan.
    pub const SHOWN: usize = 200;

    pub(super) fn all_conflicts<'a>(
        &'a self,
        entries: &'a [ManifestEntry],
    ) -> impl Iterator<Item = Conflict> + 'a {
        // The files the user has to decide on come first.
        let of = move |identical: bool| {
            self.entries.iter().filter_map(move |planned| {
                let step = planned.result.as_ref().ok()?;
                let (kind, existing_mtime) = step.conflict?;
                if (kind == ConflictKind::Identical) != identical {
                    return None;
                }
                let entry = entries.get(planned.index)?;
                Some(Conflict {
                    entry: entry.archive_path.clone(),
                    target: target(self.target_root.as_deref()?, entry),
                    kind,
                    resolution: step.action.clone(),
                    saved_mtime: entry.mtime,
                    existing_mtime,
                })
            })
        };
        of(false).chain(of(true))
    }
}

impl RestorePlan {
    /// All files of a finding that have something in their place: different ones first, then
    /// identical ones. They are made one by one, so a page of the list costs no memory.
    /// `backup` is the one the plan was made for; empty for an unknown `id`.
    pub fn plan_conflicts<'a>(
        &'a self,
        backup: &'a OpenedBackup,
        id: &FindingId,
    ) -> impl Iterator<Item = Conflict> + 'a {
        let finding = self.findings.iter().find(|finding| finding.id == *id);
        finding
            .into_iter()
            .flat_map(|finding| finding.all_conflicts(&backup.manifest.entries))
    }
}
