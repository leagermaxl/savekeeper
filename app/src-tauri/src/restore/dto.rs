//! What the page gets about backups to restore (SPEC-13 §4.7).

use std::path::Path;

use serde::Serialize;
use sk_backup::BackupStatus;
use sk_core::events::InstallStage;
use sk_restore::{Conflict, ConflictKind, FileAction, FoundBackup, OpenedBackup};
use specta::Type;
use time::OffsetDateTime;
use uuid::Uuid;

use super::options::RestoreOptionsDto;
use super::programs::ProgramsInstalledDto;
use crate::jobs::JobId;

/// A backup on a drive of this computer. Nothing of it is checked yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct FoundBackupDto {
    /// The archive or the folder; for `restore_open`.
    pub path: String,
    /// Bytes; `None` if it is not known.
    pub size: Option<u64>,
    /// It needs a password.
    pub encrypted: bool,
    /// When it was made; from the name of the file if the backup does not tell.
    #[serde(with = "time::serde::rfc3339::option")]
    #[specta(type = Option<String>)]
    pub finished_at: Option<OffsetDateTime>,
    /// Name of the computer; `None` if the backup cannot be read without a password.
    pub machine: Option<String>,
    /// `None` like `machine`.
    pub status: Option<BackupStatus>,
}

impl From<FoundBackup> for FoundBackupDto {
    fn from(found: FoundBackup) -> Self {
        Self {
            path: shown(&found.path),
            size: (found.size > 0).then_some(found.size),
            encrypted: found.encrypted,
            finished_at: found.finished_at,
            machine: found.machine,
            status: found.status,
        }
    }
}

/// The open backup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct OpenedBackupDto {
    /// The archive or the folder.
    pub path: String,
    /// Its identifier.
    pub backup_id: Uuid,
    /// When it was made.
    #[serde(with = "time::serde::rfc3339")]
    #[specta(type = String)]
    pub finished_at: OffsetDateTime,
    /// Name of the computer it is from.
    pub machine: String,
    /// Whether it is complete.
    pub status: BackupStatus,
}

impl From<&OpenedBackup> for OpenedBackupDto {
    fn from(backup: &OpenedBackup) -> Self {
        let manifest = &backup.manifest;
        Self {
            path: shown(backup.path()),
            backup_id: manifest.backup_id,
            finished_at: manifest.finished_at,
            machine: manifest.environment.machine_name.clone(),
            status: manifest.status,
        }
    }
}

/// Where the restore is, for a page that was reloaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RestoreStateDto {
    /// A backup is being opened.
    pub opening: Option<OpeningDto>,
    /// The open backup.
    pub backup: Option<OpenedBackupDto>,
    /// The options of the last `restore_plan` of this backup. The page asks for the plan again.
    pub options: Option<RestoreOptionsDto>,
    /// Programs are being installed.
    pub installing: Option<InstallingDto>,
    /// How the last installation of this backup ended.
    pub installed: Option<ProgramsInstalledDto>,
    /// An installation has started: the computer may be changed, however it ended.
    pub install_started: bool,
}

/// A backup that is being opened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct OpeningDto {
    /// For `cancel_job`.
    pub job: JobId,
    /// The archive or the folder.
    pub path: String,
}

/// The running installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct InstallingDto {
    /// For `cancel_job`.
    pub job: JobId,
    /// The chosen programs in the order of their installation.
    pub programs: Vec<ProgramStageDto>,
}

/// A program of the running installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ProgramStageDto {
    /// `PackageIdentifier`.
    pub id: String,
    /// Its last `program_install`; `None` if there was none.
    pub stage: Option<InstallStage>,
}

/// A file that has something in its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ConflictDto {
    /// Its path on this computer.
    pub target: String,
    /// What is there.
    pub kind: ConflictKindDto,
    /// What a restore does.
    pub action: ConflictActionDto,
    /// Time of the file in the backup.
    #[serde(with = "time::serde::rfc3339::option")]
    #[specta(type = Option<String>)]
    pub saved_at: Option<OffsetDateTime>,
    /// Time of the file on this computer.
    #[serde(with = "time::serde::rfc3339::option")]
    #[specta(type = Option<String>)]
    pub existing_at: Option<OffsetDateTime>,
}

/// What is in the place of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKindDto {
    /// The same content.
    Identical,
    /// A newer file, or it cannot be told which one is newer.
    TargetNewer,
    /// An older file.
    TargetOlder,
    /// A folder or a link in the place of a file, or a file in the place of a folder.
    TypeMismatch,
}

/// What a restore does with a file that has something in its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConflictActionDto {
    /// Replaces what is there and keeps it.
    Overwrite,
    /// Writes the file beside it.
    Rename {
        /// The new path.
        path: String,
    },
    /// Leaves what is there.
    Skip,
}

impl From<Conflict> for ConflictDto {
    fn from(conflict: Conflict) -> Self {
        Self {
            target: shown(&conflict.target),
            kind: match conflict.kind {
                ConflictKind::Identical => ConflictKindDto::Identical,
                ConflictKind::TargetNewer => ConflictKindDto::TargetNewer,
                ConflictKind::TargetOlder => ConflictKindDto::TargetOlder,
                ConflictKind::TypeMismatch => ConflictKindDto::TypeMismatch,
            },
            action: match &conflict.resolution {
                FileAction::Overwrite => ConflictActionDto::Overwrite,
                FileAction::Rename(path) => ConflictActionDto::Rename { path: shown(path) },
                // Something is there, so it is not «create».
                FileAction::Create | FileAction::Skip | FileAction::SkipIdentical => {
                    ConflictActionDto::Skip
                }
            },
            saved_at: conflict.saved_mtime,
            // A broken clock may have written a year that the format of the page does not have.
            existing_at: (conflict.existing_mtime).filter(|time| (0..=9999).contains(&time.year())),
        }
    }
}

/// A path for the page.
pub(super) fn shown(path: &Path) -> String {
    path.display().to_string()
}
