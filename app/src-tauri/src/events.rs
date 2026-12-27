//! Events for the page (SPEC-11 §4.2). They are sent by [`crate::jobs`].
//! `sk://scan-progress` is [`crate::progress::ScanProgressDto`].

use serde::Serialize;
use sk_core::events::Event as EngineEvent;
use specta::Type;
use tauri_specta::Event;

use crate::backup_result::BackupResultDto;
use crate::error::CmdError;
use crate::jobs::{JobId, JobKind, LockedAppDto, LockedRetryDto};

/// `sk://event`: an event of the engine with the job it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://event")]
pub struct JobEvent {
    /// The job.
    pub job: JobId,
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
