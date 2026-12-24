//! The end of a helper that cannot end by itself (SPEC-14 §4.5.3).
//!
//! A process of the same user can make a file call wait for ever (an oplock it does not
//! give up), and so can a failing disk. Such a call cannot be cancelled in general, so a
//! separate thread watches the caller, the stop signal and a deadline, and ends the
//! process if the normal way does not work within [`GRACE`]. The thread itself opens no
//! files and waits for nothing without a limit.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::guard::describe;
use super::log::Log;
use super::os::Caller;
use crate::path::to_extended;
use crate::win::process::ProcessJob;
use crate::CancellationToken;

/// Time for the normal cleanup after a stop: killing `pnputil`, removing its files.
pub(super) const GRACE: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 15 });

/// Longest time from the connection to the start of the task.
pub(super) const SETUP_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 8 } else { 60 });

/// Added to the limits of the task itself, which come first.
pub(super) const RESERVE: Duration = Duration::from_secs(60);

/// Longest wait for the removal of the staging folder before the process ends.
pub(super) const REMOVE_LIMIT: Duration = Duration::from_secs(10);

/// Longest wait for the last lines of the log.
const LOG_LIMIT: Duration = Duration::from_secs(1);

/// How often the caller and the stop signal are looked at.
const POLL: Duration = Duration::from_millis(100);

/// Attempts to remove a folder, [`REMOVE_PAUSE`] apart: the files of a killed process
/// stay open for a moment.
const REMOVE_ATTEMPTS: u32 = 10;
const REMOVE_PAUSE: Duration = Duration::from_millis(200);

/// What a task must not leave behind. The task registers it here, so that it can also be
/// cleaned up from another thread when the task is stuck.
#[derive(Debug, Clone, Default)]
pub(super) struct Cleanup(Arc<Mutex<Parts>>);

#[derive(Debug, Default)]
struct Parts {
    job: Option<Arc<ProcessJob>>,
    staging: Option<PathBuf>,
    /// Keeps the staging folder in place.
    held: Option<File>,
}

/// Forgets the job when the program has ended or its future is dropped; the job then
/// closes and kills what is left.
pub(super) struct JobSlot<'a>(&'a Cleanup);

impl Drop for JobSlot<'_> {
    fn drop(&mut self) {
        let job = lock(&self.0 .0).job.take();
        drop(job);
    }
}

impl Cleanup {
    pub(super) fn set_job(&self, job: &Arc<ProcessJob>) -> JobSlot<'_> {
        lock(&self.0).job = Some(Arc::clone(job));
        JobSlot(self)
    }

    pub(super) fn set_staging(&self, path: &Path) {
        lock(&self.0).staging = Some(path.to_path_buf());
    }

    pub(super) fn hold_staging(&self, held: File) {
        lock(&self.0).held = Some(held);
    }

    /// Removes the staging folder, if there is one.
    pub(super) fn remove_staging(&self) -> io::Result<()> {
        // The path stays until the folder is gone: the watchdog may have to take over.
        let (path, held) = {
            let mut parts = lock(&self.0);
            (parts.staging.clone(), parts.held.take())
        };
        // The handle does not share deletion.
        drop(held);
        let Some(path) = path else {
            return Ok(());
        };
        remove_tree(&path)?;
        lock(&self.0).staging = None;
        Ok(())
    }

    /// Kills the running program and removes the staging folder; gives up after `limit`.
    pub(super) fn force(&self, limit: Duration) -> Result<(), String> {
        if let Some(job) = &lock(&self.0).job {
            let _ = job.terminate();
        }
        let (sender, receiver) = sync_channel(1);
        let cleanup = self.clone();
        std::thread::Builder::new()
            .name("sk-elevation-remove".to_owned())
            .spawn(move || {
                let _ = sender.send(cleanup.remove_staging());
            })
            .map_err(|e| describe(&e))?;
        match receiver.recv_timeout(limit) {
            Ok(result) => result.map_err(|e| describe(&e)),
            Err(_) => Err("timed out".to_owned()),
        }
    }
}

/// Removes a folder of this process. `remove_dir_all` deletes links themselves and does
/// not go through them.
fn remove_tree(path: &Path) -> io::Result<()> {
    let path = to_extended(path);
    let mut attempt = 1;
    loop {
        match std::fs::remove_dir_all(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && !path.exists() => return Ok(()),
            Err(e) if attempt == REMOVE_ATTEMPTS => return Err(e),
            Err(_) => {
                attempt += 1;
                std::thread::sleep(REMOVE_PAUSE);
            }
            Ok(()) => return Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    /// The process ends the normal way, with its own exit code.
    Finished,
    /// The watchdog ends the process.
    Killing,
}

#[derive(Debug)]
struct State {
    phase: Phase,
    deadline: Instant,
    /// When the process has to be ended and why; once set, it stays.
    due: Option<(Instant, &'static str)>,
}

/// The watching thread; see the module.
pub(super) struct Watchdog {
    state: Arc<(Mutex<State>, Condvar)>,
}

impl Watchdog {
    /// Starts to watch with the deadline `limit` from now. `terminate` ends the process;
    /// it runs after the cleanup, at most once.
    pub(super) fn start(
        caller: Arc<Caller>,
        stop: CancellationToken,
        cleanup: Cleanup,
        log: Log,
        limit: Duration,
        terminate: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        let state = State {
            phase: Phase::Running,
            deadline: Instant::now() + limit,
            due: None,
        };
        let state = Arc::new((Mutex::new(state), Condvar::new()));
        let shared = Arc::clone(&state);
        std::thread::Builder::new()
            .name("sk-elevation-watchdog".to_owned())
            .spawn(move || {
                let Some(reason) = wait(&shared, &caller, &stop) else {
                    return;
                };
                log.line(&format!("the helper is stuck and is ended: {reason}"));
                if let Err(error) = cleanup.force(REMOVE_LIMIT) {
                    log.line(&format!("the staging folder is left behind: {error}"));
                }
                log.flush(LOG_LIMIT);
                terminate();
            })?;
        Ok(Self { state })
    }

    /// Sets the deadline to `limit` from now. `false`: too late, the process has to end
    /// already, so nothing that must not be interrupted may start.
    #[must_use]
    pub(super) fn extend(&self, limit: Duration) -> bool {
        let mut state = lock(&self.state.0);
        let now = Instant::now();
        // The thread may not have noticed the deadline yet.
        if state.due.is_some() || now >= state.deadline {
            return false;
        }
        state.deadline = now + limit;
        true
    }

    /// The process is about to exit with its own code. Does not return if the watchdog
    /// has already begun to end the process: there is only one exit code.
    pub(super) fn finish(self) {
        let mut state = lock(&self.state.0);
        if state.phase == Phase::Killing {
            drop(state);
            loop {
                std::thread::park();
            }
        }
        state.phase = Phase::Finished;
        self.state.1.notify_all();
    }
}

/// Waits until the process has to be ended and returns why; `None`: it ends by itself.
fn wait(
    shared: &(Mutex<State>, Condvar),
    caller: &Caller,
    stop: &CancellationToken,
) -> Option<&'static str> {
    let mut state = lock(&shared.0);
    loop {
        if state.phase == Phase::Finished {
            return None;
        }
        let now = Instant::now();
        if state.due.is_none() {
            let reason = if !caller.is_alive() {
                Some("the caller has ended")
            } else if stop.is_cancelled() {
                Some("the task was stopped")
            } else if now >= state.deadline {
                Some("the time is over")
            } else {
                None
            };
            state.due = reason.map(|reason| (now + GRACE, reason));
        }
        if let Some((_, reason)) = state.due.filter(|(at, _)| now >= *at) {
            state.phase = Phase::Killing;
            return Some(reason);
        }
        state = shared
            .1
            .wait_timeout(state, POLL)
            .map_or_else(|e| e.into_inner().0, |(state, _)| state);
    }
}

/// The data stays valid even if another thread panicked while holding the lock; no lock
/// is held during a call that can wait.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
