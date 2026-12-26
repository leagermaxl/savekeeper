//! Events for the page (SPEC-11 §4.2). They are sent by [`crate::jobs`].
//! `sk://scan-progress` is [`crate::progress::ScanProgressDto`].

use serde::Serialize;
use sk_core::events::Event as EngineEvent;
use specta::Type;
use tauri_specta::Event;

use crate::error::CmdError;
use crate::jobs::{JobId, JobKind};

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
