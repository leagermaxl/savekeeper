//! Long operations in the background (SPEC-11 §4.1, §4.3).
//!
//! [`Jobs`] knows which ones are running and which may run together, [`start`] runs one and
//! sends its events to the page. What a job does is up to its caller, like [`scan`].

pub mod backup;
mod bridge;
mod cloud;
mod feed;
pub mod folder;
mod locked;
pub mod manifest;
pub mod scan;
#[cfg(test)]
pub mod test_page;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use serde::Serialize;
use sk_core::events::Event;
use sk_core::CancellationToken;
use specta::Type;
use tokio::sync::{oneshot, Notify};
use uuid::Uuid;

use crate::backup_result::{BackupEnded, BackupOutcome, BackupResultDto};
use crate::closing::{CloseKind, Unfinished};
use crate::error::CmdError;
use crate::progress::{ScanProgress, ScanProgressDto, ScanRunState};
use crate::taskbar::{Look, Share};

pub use bridge::{start, JobContext, JobError, JobSpec};
pub use cloud::CloudConfirmationDto;
use cloud::PendingConfirmation;
use locked::Waiting;
pub use locked::{Answer, LockedAppDto, LockedRetryDto};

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
    /// Only for backups.
    share: Share,
    /// A backup that waits for the user.
    waiting: Option<Waiting>,
    /// A scan that asks about the cloud.
    confirmation: Option<PendingConfirmation>,
    /// How the backup ended. It stays until the next one: the page may be reloaded.
    result: Option<BackupEnded>,
}

impl JobHandle {
    /// The question about the cloud appeared (`open`) or was answered.
    fn cloud_question(&mut self, open: bool) {
        if let Some(progress) = &mut self.progress {
            progress.cloud_question(open, Instant::now());
            self.changed.notify_one();
        }
    }
}

/// Unfinished backups are being deleted: until this is dropped, no backup starts.
#[derive(Debug)]
pub struct Deletion(Arc<AtomicUsize>);

impl Drop for Deletion {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

/// What [`Jobs::begin`] gives to the new job.
struct Begun {
    id: JobId,
    cancel: CancellationToken,
    changed: Arc<Notify>,
    /// Ends of the jobs that this one has stopped and must wait for.
    wait_for: Vec<CancellationToken>,
}

/// Jobs that are running, the last scan if it failed, and the last backup.
#[derive(Default)]
pub struct Jobs {
    jobs: Mutex<HashMap<JobId, JobHandle>>,
    /// Number of scans started so far. It is used only under the lock of `jobs`.
    scans: AtomicU64,
    /// Number of living [`Deletion`]s. It grows only under the lock of `jobs`.
    deletions: Arc<AtomicUsize>,
    /// The last scan or backup has failed, and the user is still looking at the error. It is
    /// used only under the lock of `jobs`.
    error: AtomicBool,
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
        // A deletion must not meet the files of a backup that has just started.
        if kind == JobKind::Backup && self.deletions.load(Ordering::Acquire) > 0 {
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
            share: Share::default(),
            waiting: None,
            confirmation: None,
            result: None,
        };
        jobs.insert(begun.id, handle);
        if kind == JobKind::Scan {
            self.scans.fetch_add(1, Ordering::Relaxed);
        }
        if matches!(kind, JobKind::Scan | JobKind::Backup) {
            self.error.store(false, Ordering::Relaxed);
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
        // It is too late to answer.
        job.waiting = None;
        job.confirmation = None;
        job.cancel.cancel();
        job.changed.notify_one();
    }

    /// Asks all jobs to stop. Returns what is cancelled at their ends.
    pub fn cancel_all(&self) -> Vec<CancellationToken> {
        let running: Vec<_> = self
            .lock()
            .iter()
            .filter(|(_, job)| !job.ended.is_cancelled())
            .map(|(id, job)| (*id, job.ended.clone()))
            .collect();
        running
            .into_iter()
            .map(|(id, ended)| {
                self.cancel(id);
                ended
            })
            .collect()
    }

    /// The running job that the window must not be closed without a question about: the backup
    /// if there are two.
    pub fn unfinished(&self) -> Option<Unfinished> {
        let jobs = self.lock();
        [
            (JobKind::Backup, CloseKind::Backup),
            (JobKind::Scan, CloseKind::Scan),
        ]
        .into_iter()
        .find_map(|(wanted, kind)| {
            let (id, job) = jobs
                .iter()
                .find(|(_, job)| job.kind == wanted && !job.ended.is_cancelled())?;
            Some(Unfinished {
                job: *id,
                kind,
                ended: job.ended.clone(),
            })
        })
    }

    /// What the taskbar icon has to show; about the backup if a scan is running too.
    pub fn look(&self) -> Look {
        let jobs = self.lock();
        let running = |kind| {
            jobs.values()
                .find(|job| job.kind == kind && !job.ended.is_cancelled())
        };
        if let Some(backup) = running(JobKind::Backup) {
            return match (&backup.waiting, backup.share.percent()) {
                (Some(_), percent) => Look::Paused(percent.unwrap_or(100)),
                (None, Some(percent)) => Look::Share(percent),
                (None, None) => Look::None,
            };
        }
        if let Some(scan) = running(JobKind::Scan) {
            let state = scan.progress.as_ref().map(ScanProgress::state);
            return match state {
                Some(ScanRunState::WaitingCloud) => Look::Paused(100),
                _ => Look::Busy,
            };
        }
        if self.error.load(Ordering::Relaxed) {
            Look::Error
        } else {
            Look::None
        }
    }

    /// The user has left the screen with the error.
    pub fn forget_error(&self) {
        let _jobs = self.lock();
        self.error.store(false, Ordering::Relaxed);
    }

    /// A scan asks whether it may send this (SPEC-11 §4.12). The answer never comes if the scan
    /// is stopped.
    pub fn ask_about_cloud(&self, dto: CloudConfirmationDto) -> oneshot::Receiver<bool> {
        let (answer, receiver) = oneshot::channel();
        let mut jobs = self.lock();
        let job = jobs.get_mut(&dto.job);
        if let Some(job) = job.filter(|job| !job.cancel.is_cancelled()) {
            job.confirmation = Some(PendingConfirmation { dto, answer });
            job.cloud_question(true);
        }
        receiver
    }

    /// The question about the cloud that waits for an answer.
    pub fn cloud_confirmation(&self) -> Option<CloudConfirmationDto> {
        self.lock()
            .values()
            .find_map(|job| Some(job.confirmation.as_ref()?.dto.clone()))
    }

    /// The scan `id` goes on with this answer, or `not_pending`: only the first one counts.
    /// Returns whether the answer may be remembered.
    pub fn answer_about_cloud(&self, id: JobId, send: bool) -> Result<bool, CmdError> {
        let mut jobs = self.lock();
        let not_pending = || CmdError::new("not_pending");
        let job = jobs.get_mut(&id).ok_or_else(not_pending)?;
        let pending = job.confirmation.take().ok_or_else(not_pending)?;
        job.cloud_question(false);
        pending.answer.send(send).map_err(|_| not_pending())?;
        Ok(pending.dto.can_remember)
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
        refuse_during_backup(&self.lock())
    }

    /// Unfinished backups may be deleted as long as the answer lives; `busy` while a backup is
    /// running.
    pub fn begin_deletion(&self) -> Result<Deletion, CmdError> {
        let jobs = self.lock();
        refuse_during_backup(&jobs)?;
        self.deletions.fetch_add(1, Ordering::Relaxed);
        Ok(Deletion(Arc::clone(&self.deletions)))
    }

    /// The backup `id` cannot read the files of `apps` and waits. The answer never comes if the
    /// backup is cancelled.
    pub fn wait_for_answer(&self, id: JobId, apps: Vec<LockedAppDto>) -> oneshot::Receiver<Answer> {
        let (answer, receiver) = oneshot::channel();
        let mut jobs = self.lock();
        if let Some(job) = jobs.get_mut(&id).filter(|job| !job.cancel.is_cancelled()) {
            job.waiting = Some(Waiting { apps, answer });
            job.changed.notify_one();
        }
        receiver
    }

    /// The programs the backup waits for; `None` if it does not.
    pub fn locked(&self, id: JobId) -> Option<Vec<LockedAppDto>> {
        let jobs = self.lock();
        let waiting = jobs.get(&id)?.waiting.as_ref()?;
        Some(waiting.apps.clone())
    }

    /// The backup goes on, or `not_waiting`: only the first answer counts.
    pub fn answer(&self, id: JobId, answer: Answer) -> Result<(), CmdError> {
        let waiting = self.lock().get_mut(&id).and_then(|job| {
            job.changed.notify_one();
            job.waiting.take()
        });
        waiting
            .and_then(|waiting| waiting.answer.send(answer).ok())
            .ok_or_else(|| CmdError::new("not_waiting"))
    }

    /// The backup has this result. The job itself may still be running.
    fn backup_ended(&self, id: JobId, ended: BackupEnded) {
        if let Some(job) = self.lock().get_mut(&id) {
            job.result = Some(ended);
        }
    }

    /// How the last backup ended; `None` if it is not `id` or still running.
    pub fn backup_result(&self, id: JobId) -> Option<BackupResultDto> {
        self.ended_backup(id, |ended| Some(ended.dto.clone()))
    }

    /// Something of the result of the last backup.
    pub fn ended_backup<T>(
        &self,
        id: JobId,
        read: impl FnOnce(&BackupEnded) -> Option<T>,
    ) -> Option<T> {
        read(self.lock().get(&id)?.result.as_ref()?)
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
        if let Some(job) = self.lock().get_mut(&id) {
            job.share.apply(event);
            if let Some(progress) = &mut job.progress {
                progress.apply(event, now);
            }
        }
    }

    /// Progress of the job, and when it becomes slow by itself.
    fn progress(&self, id: JobId, now: Instant) -> Option<(ScanProgressDto, Option<Instant>)> {
        let jobs = self.lock();
        let progress = jobs.get(&id)?.progress.as_ref()?;
        Some((progress.snapshot(id, now), progress.slow_at(now)))
    }

    /// The job is over: others may start. A failed scan and every backup stay until the next one,
    /// everything else is forgotten. `false` if it was over before.
    fn end(&self, id: JobId, error: Option<&CmdError>, now: Instant) -> bool {
        let mut jobs = self.lock();
        let Some(job) = jobs.get_mut(&id).filter(|job| !job.ended.is_cancelled()) else {
            return false;
        };
        job.ended.cancel();
        let broken = |ended: &BackupEnded| ended.dto.outcome == BackupOutcome::VerifyFailed;
        if job.result.as_ref().is_some_and(broken)
            || error.is_some() && matches!(job.kind, JobKind::Scan | JobKind::Backup)
        {
            self.error.store(true, Ordering::Relaxed);
        }
        job.confirmation = None;
        if job.kind == JobKind::Backup {
            job.waiting = None;
            // It has always one, whatever has crashed.
            job.result
                .get_or_insert_with(|| BackupEnded::without_result(error.cloned()));
        } else if let (Some(progress), Some(error)) = (&mut job.progress, error) {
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

fn refuse_during_backup(jobs: &HashMap<JobId, JobHandle>) -> Result<(), CmdError> {
    let is_running = |job: &JobHandle| job.kind == JobKind::Backup && !job.ended.is_cancelled();
    if jobs.values().any(is_running) {
        return Err(CmdError::new("busy"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "jobs_tests.rs"]
mod tests;
