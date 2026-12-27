//! Long operations in the background (SPEC-11 §4.1, §4.3).
//!
//! [`Jobs`] knows which ones are running and which may run together, [`start`] runs one and
//! sends its events to the page. What a job does is up to its caller, like [`scan`].

mod bridge;
mod feed;
pub mod manifest;
pub mod scan;
#[cfg(test)]
pub mod test_page;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde::Serialize;
use sk_core::events::Event;
use sk_core::CancellationToken;
use specta::Type;
use tokio::sync::Notify;
use uuid::Uuid;

use crate::error::CmdError;
use crate::progress::{ScanProgress, ScanProgressDto};

pub use bridge::{start, JobContext, JobError, JobSpec};

/// Identifier of a job.
pub type JobId = Uuid;

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    /// Scan of the computer.
    Scan,
    /// Backup of the selection.
    Backup,
    /// Measuring a folder of the user.
    #[cfg_attr(not(test), expect(dead_code, reason = "`add_user_finding`, T-11-08"))]
    AddFolder,
    /// Download of the game database.
    Manifest,
}

impl JobKind {
    /// Whether `new` is refused while this job is running.
    fn blocks(self, new: Self) -> bool {
        match self {
            Self::Scan => matches!(new, Self::Scan | Self::AddFolder | Self::Manifest),
            Self::Backup => matches!(new, Self::Backup | Self::AddFolder),
            Self::AddFolder => matches!(new, Self::Scan | Self::Backup | Self::AddFolder),
            Self::Manifest => new == Self::Manifest,
        }
    }

    /// Whether `new` stops this job and waits for its end. A scan reads and writes the same
    /// file as an update of the game database (SPEC-11 §4.16).
    fn yields_to(self, new: Self) -> bool {
        self == Self::Manifest && new == Self::Scan
    }
}

/// A job.
struct JobHandle {
    kind: JobKind,
    cancel: CancellationToken,
    /// Cancelled when the job is over. Unlike a `JoinHandle` it lets several others wait.
    ended: CancellationToken,
    /// Wakes the bridge after a change of `progress` that no event brought.
    changed: Arc<Notify>,
    /// Only for scans.
    progress: Option<ScanProgress>,
}

/// What [`Jobs::begin`] gives to the new job.
struct Begun {
    id: JobId,
    cancel: CancellationToken,
    changed: Arc<Notify>,
    /// Ends of the jobs that this one has stopped and must wait for.
    wait_for: Vec<CancellationToken>,
}

/// Jobs that are running, and the last scan if it failed.
#[derive(Default)]
pub struct Jobs {
    jobs: Mutex<HashMap<JobId, JobHandle>>,
    /// Number of scans started so far. It is used only under the lock of `jobs`.
    scans: AtomicU64,
}

impl Jobs {
    /// Registers a new job, or answers `busy`.
    fn begin(&self, kind: JobKind, progress: Option<ScanProgress>) -> Result<Begun, CmdError> {
        let mut jobs = self.lock();
        let running = |job: &&JobHandle| !job.ended.is_cancelled();
        if jobs
            .values()
            .filter(running)
            .any(|job| job.kind.blocks(kind))
        {
            return Err(CmdError::new("busy"));
        }
        let wait_for = jobs
            .values()
            .filter(running)
            .filter(|job| job.kind.yields_to(kind))
            .map(|job| {
                job.cancel.cancel();
                job.ended.clone()
            })
            .collect();
        // What is left of the previous job of this kind.
        jobs.retain(|_, job| job.kind != kind);
        let begun = Begun {
            id: Uuid::new_v4(),
            cancel: CancellationToken::new(),
            changed: Arc::default(),
            wait_for,
        };
        let handle = JobHandle {
            kind,
            cancel: begun.cancel.clone(),
            ended: CancellationToken::new(),
            changed: Arc::clone(&begun.changed),
            progress,
        };
        jobs.insert(begun.id, handle);
        if kind == JobKind::Scan {
            self.scans.fetch_add(1, Ordering::Relaxed);
        }
        Ok(begun)
    }

    /// Asks a job to stop. Nothing happens if it has ended or never existed.
    pub fn cancel(&self, id: JobId) {
        let mut jobs = self.lock();
        let Some(job) = jobs.get_mut(&id).filter(|job| !job.ended.is_cancelled()) else {
            return;
        };
        if let Some(progress) = &mut job.progress {
            progress.stop(Instant::now());
        }
        job.cancel.cancel();
        job.changed.notify_one();
    }

    /// The question about the cloud of the scan `id` appeared (`open`) or was answered
    /// (SPEC-11 §4.12).
    #[cfg_attr(not(test), expect(dead_code, reason = "`CloudConfirmation`, T-11-09"))]
    pub fn cloud_question(&self, id: JobId, open: bool) {
        if let Some(job) = self.lock().get_mut(&id) {
            if let Some(progress) = &mut job.progress {
                progress.cloud_question(open, Instant::now());
                job.changed.notify_one();
            }
        }
    }

    /// The running scan, or the last one if it failed.
    pub fn scan_progress(&self, now: Instant) -> Option<ScanProgressDto> {
        // `begin` leaves at most one.
        self.lock()
            .iter()
            .find_map(|(id, job)| Some(job.progress.as_ref()?.snapshot(*id, now)))
    }

    /// Forgets the failed scan: its error is no longer of interest.
    pub fn forget_failed_scan(&self) {
        forget_failed_scan(&mut self.lock());
    }

    /// Number of scans started so far, or `busy` while one is running.
    pub fn scans(&self) -> Result<u64, CmdError> {
        let jobs = self.lock();
        let is_running = |job: &JobHandle| job.kind == JobKind::Scan && !job.ended.is_cancelled();
        if jobs.values().any(is_running) {
            return Err(CmdError::new("busy"));
        }
        Ok(self.scans.load(Ordering::Relaxed))
    }

    /// Answers `busy` while a backup is running.
    pub fn refuse_during_backup(&self) -> Result<(), CmdError> {
        let is_running = |job: &JobHandle| job.kind == JobKind::Backup && !job.ended.is_cancelled();
        if self.lock().values().any(is_running) {
            return Err(CmdError::new("busy"));
        }
        Ok(())
    }

    /// Opens a report with `open`, or answers `busy` if a scan has started since
    /// [`Jobs::scans`] gave `scans`. No scan starts meanwhile. Forgets the failed scan.
    pub fn open_after_scans(&self, scans: u64, open: impl FnOnce()) -> Result<(), CmdError> {
        let mut jobs = self.lock();
        if self.scans.load(Ordering::Relaxed) != scans {
            return Err(CmdError::new("busy"));
        }
        forget_failed_scan(&mut jobs);
        open();
        Ok(())
    }

    /// Takes an event of the job into its progress.
    fn apply(&self, id: JobId, event: &Event, now: Instant) {
        if let Some(progress) = self
            .lock()
            .get_mut(&id)
            .and_then(|job| job.progress.as_mut())
        {
            progress.apply(event, now);
        }
    }

    /// Progress of the job, and when it becomes slow by itself.
    fn progress(&self, id: JobId, now: Instant) -> Option<(ScanProgressDto, Option<Instant>)> {
        let jobs = self.lock();
        let progress = jobs.get(&id)?.progress.as_ref()?;
        Some((progress.snapshot(id, now), progress.slow_at(now)))
    }

    /// The job is over: others may start. A failed scan stays until the next one, everything
    /// else is forgotten. `false` if it was over before.
    fn end(&self, id: JobId, error: Option<&CmdError>, now: Instant) -> bool {
        let mut jobs = self.lock();
        let Some(job) = jobs.get_mut(&id).filter(|job| !job.ended.is_cancelled()) else {
            return false;
        };
        job.ended.cancel();
        if let (Some(progress), Some(error)) = (&mut job.progress, error) {
            progress.fail(error.clone(), now);
        } else {
            jobs.remove(&id);
        }
        true
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<JobId, JobHandle>> {
        // Every change is complete before anything that could panic.
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn forget_failed_scan(jobs: &mut HashMap<JobId, JobHandle>) {
    jobs.retain(|_, job| !(job.kind == JobKind::Scan && job.ended.is_cancelled()));
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
