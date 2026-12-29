//! The Journal: messages of scans and backups and failed commands (SPEC-11 §4.17).
//!
//! [`Journal`] keeps the messages as they came. [`View`] turns them into the records of the
//! screen and cleans them. The messages of an open report stay in the report.

mod dto;
mod records;

use std::collections::VecDeque;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sk_core::model::{ScanIssue, ScanReport};
use tauri::{AppHandle, Manager, Runtime};
use tauri_specta::Event;
use time::OffsetDateTime;
use tokio::sync::Notify;

use crate::error::CmdError;
use crate::events::JournalChanged;
use crate::jobs::{JobId, JobKind};
use crate::progress::{ScanProgressDto, ScanRunState};
use crate::state::AppState;

pub use dto::JournalDto;
pub use records::View;
use records::{message_id, ScanView};

/// Messages of backups and commands that are kept; older ones are dropped.
const LIMIT: usize = 500;

/// Between two `sk://journal-changed`.
const INTERVAL: Duration = Duration::from_millis(500);

/// Refusals that the page explains next to the button or the field (SPEC-11 §4.1, §4.17).
const EXPECTED: [&str; 32] = [
    "backup_blocked",
    "bad_endpoint",
    "bad_glob",
    "busy",
    "cancelled",
    "config_read_only",
    "empty_value",
    "file_missing",
    "folder_not_allowed",
    "folder_unreadable",
    "glob_matches_all",
    "huge_file_not_confirmed",
    "no_report",
    "not_pending",
    "not_unknown",
    "not_waiting",
    "nothing_to_scan",
    "passphrase_required",
    "plan_outdated",
    "restore_backup_gone",
    "restore_backup_missing",
    "restore_bad_passphrase",
    "restore_damaged",
    "restore_newer_backup",
    "restore_not_a_backup",
    "restore_not_open",
    "restore_passphrase_required",
    "restore_unsafe",
    "scan_unreadable",
    "unknown_partial",
    "winget_missing",
    "winget_outdated",
];

/// Messages since the start of the program. Nothing is written to disk.
#[derive(Default)]
pub struct Journal {
    buffer: Mutex<Buffer>,
    /// Wakes [`announce`]. A change during its pause is remembered.
    changed: Notify,
}

#[derive(Default)]
struct Buffer {
    /// Oldest first, at most [`LIMIT`].
    entries: VecDeque<Entry>,
    /// For the ids of records that have no other name.
    next_id: u64,
    /// The backup [`JournalDto::backup_attention`] counts.
    last_backup: Option<JobId>,
    /// The scan that started last, and what it has reported.
    scan: Option<(JobId, Vec<ScanIssue>)>,
    /// The open report is a saved one.
    reopened: bool,
}

/// A message of a backup or a command.
#[derive(Debug, Clone)]
struct Entry {
    /// Id of its record.
    record: String,
    at: OffsetDateTime,
    /// The backup; `None` for a command.
    backup: Option<JobId>,
    content: Content,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Content {
    /// `Event::Issue` of a backup.
    Issue(ScanIssue),
    /// How a backup ended.
    End(BackupEnd),
    /// A command failed.
    Action(CmdError),
}

/// An end of a backup that the Journal tells about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupEnd {
    /// There is no backup.
    Failed(CmdError),
    /// `not_saved_total` is not 0.
    NotSaved {
        /// Findings with files that were not saved.
        findings: u32,
        /// `report.html` is a file that can be opened.
        has_report: bool,
    },
}

impl Journal {
    /// Records why a command failed and returns the error with the id of the record. Expected
    /// refusals are returned as they are.
    pub fn record(&self, error: CmdError) -> CmdError {
        if error.journal_id.is_some() || EXPECTED.contains(&error.code.as_str()) {
            return error;
        }
        let id = self.add(None, Content::Action(error.clone()));
        CmdError {
            journal_id: Some(id),
            ..error
        }
    }

    /// A job has started, but has not reported anything yet.
    pub fn job_started(&self, job: JobId, kind: JobKind) {
        match kind {
            JobKind::Scan => self.lock().scan = Some((job, Vec::new())),
            JobKind::Backup => self.lock().last_backup = Some(job),
            _ => return,
        }
        self.changed.notify_one();
    }

    /// `Event::Issue` of a job.
    pub fn issue(&self, job: JobId, kind: JobKind, issue: &ScanIssue) {
        match kind {
            JobKind::Scan => {
                if let Some((_, issues)) = self.lock().scan.as_mut().filter(|scan| scan.0 == job) {
                    issues.push(issue.clone());
                }
                self.changed.notify_one();
            }
            JobKind::Backup => {
                self.add(Some(job), Content::Issue(issue.clone()));
            }
            // They are part of an action, which has one result.
            _ => {}
        }
    }

    /// A job is over: what is shown about the scan may be different now. An error of a job
    /// that a command has started is like one of the command itself. The reason of a failed
    /// scan is above the records, and a backup has [`Self::backup_ended`].
    pub fn job_ended(&self, kind: JobKind, error: Option<CmdError>) -> Option<CmdError> {
        match kind {
            JobKind::Scan | JobKind::Backup => {
                self.changed.notify_one();
                error
            }
            _ => error.map(|error| self.record(error)),
        }
    }

    /// The backup `job` has ended with something to tell. Returns the id of the record.
    pub fn backup_ended(&self, job: JobId, end: BackupEnd) -> String {
        self.add(Some(job), Content::End(end))
    }

    /// Another report is open. To be called under its lock.
    pub fn report_opened(&self, reopened: bool) {
        self.lock().reopened = reopened;
        self.changed.notify_one();
    }

    /// The user has changed the open report. To be called under its lock.
    pub fn report_changed(&self) {
        self.changed.notify_one();
    }

    /// The error of the last scan is forgotten.
    pub fn scan_forgotten(&self) {
        self.changed.notify_one();
    }

    /// Everything as it is now; `scan` is the running or the failed one. To be called under
    /// the lock of the report.
    pub fn view(&self, report: Option<Arc<ScanReport>>, scan: Option<ScanProgressDto>) -> View {
        let buffer = self.lock();
        let scan = scan.map(|ScanProgressDto { job, state, .. }| {
            let reported = buffer.scan.as_ref().filter(|scan| scan.0 == job);
            let issues = reported.map(|scan| scan.1.clone()).unwrap_or_default();
            match state {
                ScanRunState::Failed { error } => ScanView::Failed { error, issues },
                _ => ScanView::Running { job, issues },
            }
        });
        View {
            entries: buffer.entries.iter().cloned().collect(),
            last_backup: buffer.last_backup,
            scan: scan.unwrap_or(ScanView::Report {
                reopened: buffer.reopened,
            }),
            report,
        }
    }

    /// Adds a message and returns the id of its record.
    fn add(&self, backup: Option<JobId>, content: Content) -> String {
        let mut buffer = self.lock();
        let origin = if backup.is_some() { "backup" } else { "action" };
        let known = match &content {
            Content::Issue(issue) => Some(message_id(origin, issue)),
            // Every backup has its own number of findings and its own report.
            Content::End(BackupEnd::NotSaved { .. }) => None,
            // The same code with the same arguments.
            Content::End(BackupEnd::Failed(_)) | Content::Action(_) => {
                let same = buffer.entries.iter().find(|entry| entry.content == content);
                same.map(|entry| entry.record.clone())
            }
        };
        let record = known.unwrap_or_else(|| {
            buffer.next_id += 1;
            format!("{origin}:{}", buffer.next_id)
        });
        if buffer.entries.len() == LIMIT {
            buffer.entries.pop_front();
        }
        buffer.entries.push_back(Entry {
            record: record.clone(),
            at: OffsetDateTime::now_utc(),
            backup,
            content,
        });
        drop(buffer);
        self.changed.notify_one();
        record
    }

    fn lock(&self) -> MutexGuard<'_, Buffer> {
        // Every change is complete before anything that could panic.
        self.buffer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Tells the page about changes of the Journal, at most twice a second (SPEC-11 §4.2).
pub fn announce<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let tell = || {
            if let Err(error) = state.journal_view().attention().emit(&app) {
                tracing::error!(%error, "the page got no news of the Journal");
            }
        };
        tell_changes(&state.journal, tell, || tokio::time::sleep(INTERVAL)).await;
    });
}

/// Calls `tell` after a change and waits for `pause` before the next one. A change during the
/// pause is told after it.
async fn tell_changes<F: Future<Output = ()>>(
    journal: &Journal,
    tell: impl Fn(),
    pause: impl Fn() -> F,
) {
    loop {
        journal.changed.notified().await;
        tell();
        pause().await;
    }
}

impl View {
    /// `sk://journal-changed`.
    pub fn attention(&self) -> JournalChanged {
        JournalChanged {
            scan_attention: self.scan_attention(),
            backup_attention: self.backup_attention(),
        }
    }
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
