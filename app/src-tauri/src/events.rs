//! Events for the page (SPEC-11 §4.2). They are sent by [`crate::jobs`].
//! `sk://scan-progress` is [`crate::progress::ScanProgressDto`].

use serde::Serialize;
use sk_core::events::Event as EngineEvent;
use sk_core::model::FindingId;
use specta::Type;
use tauri_specta::Event;

use crate::backup_result::BackupResultDto;
use crate::closing::CloseKind;
use crate::error::CmdError;
use crate::jobs::{CloudConfirmationDto, JobId, JobKind, LockedAppDto, LockedRetryDto};
use crate::restore::dto::OpenedBackupDto;
use crate::restore::programs::ProgramsInstalledDto;

/// `sk://event`: an event of the engine with the job it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://event")]
pub struct JobEvent {
    /// The job.
    pub job: JobId,
    /// What it does: a restore sends `backup_progress` too.
    pub kind: JobKind,
    /// What happened.
    pub event: EngineEvent,
}

/// `sk://job-finished`: the last event of every job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://job-finished")]
pub struct JobFinished {
    /// The job.
    pub job: JobId,
    /// What it did. A page that was reloaded does not know its job by the id.
    pub kind: JobKind,
    /// How it ended.
    pub outcome: JobOutcome,
    /// Why it failed; only with [`JobOutcome::Error`].
    pub error: Option<CmdError>,
}

/// `sk://cloud-confirmation`: the scan waits for `answer_cloud_confirmation`.
#[derive(Debug, Clone, PartialEq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://cloud-confirmation")]
pub struct CloudConfirmationAsked {
    /// The same as from `get_cloud_confirmation`.
    pub confirmation: CloudConfirmationDto,
}

/// `sk://backup-locked`: the backup waits for `retry_locked` or `finalize_backup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://backup-locked")]
pub struct BackupLocked {
    /// The backup.
    pub job: JobId,
    /// Who holds which files, like `get_locked`.
    pub apps: Vec<LockedAppDto>,
    /// What came of the last «Try again»; `None` the first time.
    pub retried: Option<LockedRetryDto>,
}

/// `sk://backup-finished`: how the backup ended, whatever came of it. It comes before
/// `sk://job-finished`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://backup-finished")]
pub struct BackupFinished {
    /// The backup.
    pub job: JobId,
    /// The same as from `get_backup_result`.
    pub result: BackupResultDto,
}

/// `sk://restore-opened`: the backup is open and can be planned. It comes before
/// `sk://job-finished`; a job that was stopped or has failed sends only that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://restore-opened")]
pub struct RestoreOpened {
    /// The job.
    pub job: JobId,
    /// The same as from `get_restore_state`.
    pub backup: OpenedBackupDto,
}

/// `sk://restore-programs-finished`: how the installation of programs ended, whatever came of
/// it. It comes before `sk://job-finished`; what a crash leaves is only that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://restore-programs-finished")]
pub struct RestoreProgramsFinished {
    /// The job.
    pub job: JobId,
    /// The same as from `get_restore_state`.
    pub result: ProgramsInstalledDto,
}

/// `sk://manifest-updated`: how an update of the game database ended. It comes before
/// `sk://job-finished`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://manifest-updated")]
pub struct ManifestUpdated {
    /// The job.
    pub job: JobId,
    /// What came of it.
    pub outcome: ManifestOutcome,
}

/// What came of an update of the game database (SPEC-11 §4.16).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ManifestOutcome {
    /// A new one was downloaded.
    Updated {
        /// Number of games.
        games: u32,
    },
    /// There is nothing newer.
    NotModified,
    /// The old one stays in use.
    Failed {
        /// Why: `timeout`, `connect`, `HTTP 500` or the text of an error.
        reason: String,
    },
    /// The user or a new scan stopped it.
    Cancelled,
}

/// `sk://user-finding`: a folder was measured and is in the open report (SPEC-11 §4.13). It
/// comes before `sk://job-finished`; a job that was stopped or has failed sends only that one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://user-finding")]
pub struct UserFinding {
    /// The job.
    pub job: JobId,
    /// What came of it.
    pub outcome: UserFindingOutcome,
}

/// What came of a folder of the user; [`sk_engine::UserFindingOutcome`] for the page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UserFindingOutcome {
    /// It is in the report and selected.
    Added {
        /// The finding.
        id: FindingId,
        /// Findings inside the folder that were not selected before and are now.
        also_selected: u32,
    },
    /// The report already had a finding for the whole folder; it is selected.
    AlreadyListed {
        /// That finding.
        id: FindingId,
    },
    /// A selected finding saves the whole folder already; nothing has changed.
    AlreadyIncluded {
        /// That finding.
        parent: FindingId,
    },
}

impl From<sk_engine::UserFindingOutcome> for UserFindingOutcome {
    fn from(outcome: sk_engine::UserFindingOutcome) -> Self {
        use sk_engine::UserFindingOutcome as Outcome;
        match outcome {
            Outcome::Added { id, also_selected } => Self::Added { id, also_selected },
            Outcome::AlreadyListed { id } => Self::AlreadyListed { id },
            Outcome::AlreadyIncluded { parent } => Self::AlreadyIncluded { parent },
        }
    }
}

/// `sk://close-requested`: the user closes the window while a job is running. The page shows the
/// question and answers with `close_request_shown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://close-requested")]
pub struct CloseRequested {
    /// What would be stopped.
    pub kind: CloseKind,
}

/// `sk://journal-changed`: there is something new in the Journal, at most twice a second. The
/// page asks for the rest with `get_journal` if it shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://journal-changed")]
pub struct JournalChanged {
    /// Records of the scan in the first two sections (SPEC-11 §4.17).
    pub scan_attention: u32,
    /// The same for the last backup.
    pub backup_attention: u32,
}

/// How a job ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum JobOutcome {
    /// Its result is ready.
    Ok,
    /// The user stopped it.
    Cancelled,
    /// It failed.
    Error,
}
