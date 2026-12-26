//! Finds backups on the drives of this computer (SPEC-13 FR-13-20, T-13-11).

mod scan;
mod summary;
mod watch;

use std::cmp::Reverse;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use sk_backup::BackupStatus;
use sk_core::env::{DriveInfo, DriveKind};
use sk_core::CancellationToken;
use time::OffsetDateTime;

use watch::Watch;

/// How often the search looks at `cancel` and at the drives.
const TICK: Duration = Duration::from_millis(10);

/// A backup found by [`find_backups`]. Nothing in it is checked: [`open`](crate::open())
/// may still refuse the backup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundBackup {
    /// The archive or the folder.
    pub path: PathBuf,
    /// Size of the archive. Of a folder, what its manifest says; 0 if it does not.
    pub size: u64,
    /// A passphrase is needed. What the backup has is not known then.
    pub encrypted: bool,
    /// From the manifest. If that cannot be read (it is encrypted, damaged or only in the
    /// cloud), the date in the file name, read as local time; `None` if there is none.
    pub finished_at: Option<OffsetDateTime>,
    /// Name of the computer the backup is from, if the manifest can be read.
    pub machine: Option<String>,
    /// Status of the backup, if the manifest can be read and this version knows it.
    pub status: Option<BackupStatus>,
}

/// How long a drive may take.
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// Without an answer to one request.
    silence: Duration,
    /// For everything, so that a slow or forged one does not hold up the list forever.
    total: Duration,
}

const LIMITS: Limits = Limits {
    silence: Duration::from_secs(3),
    total: Duration::from_secs(30),
};

/// Looks for backups in the root of every fixed and removable drive and in the folders
/// there, newest first; those without a date are last. Only reads, and downloads nothing
/// from a cloud.
///
/// The drives are searched at the same time. One that does not answer for 3 s is given up,
/// with what was found on it until then. After `cancel` the function returns at once with
/// what it has.
///
/// Blocks, so do not call it on a UI thread.
pub fn find_backups(drives: &[DriveInfo], cancel: &CancellationToken) -> Vec<FoundBackup> {
    search(roots(drives), LIMITS, &Instant::now, cancel, scan::drive)
}

/// The drives to search. Without a file system there is no medium in the drive or it is
/// locked, and Windows could show a message about that.
fn roots(drives: &[DriveInfo]) -> Vec<PathBuf> {
    drives
        .iter()
        .filter(|drive| matches!(drive.kind, DriveKind::Fixed | DriveKind::Removable))
        .filter(|drive| drive.fs.is_some())
        .map(|drive| PathBuf::from(format!(r"{}:\", drive.letter)))
        .collect()
}

/// The threads that search a drive now, of all searches. A request to the OS cannot be
/// interrupted, so the thread of a search that was given up ends when the drive answers.
static WORKERS: Mutex<Vec<(PathBuf, Worker)>> = Mutex::new(Vec::new());

/// A thread that searches a drive.
#[derive(Clone)]
struct Worker {
    watch: Arc<Watch>,
    /// Dead when the thread has ended, also by a panic.
    alive: Weak<()>,
}

/// The thread that searches this drive. There is only one at a time: with a drive that never
/// answers they would pile up. If there is none, `spawn` starts it, and the second value is
/// `true`.
fn worker_for(root: &Path, spawn: impl FnOnce() -> Worker) -> (Worker, bool) {
    let mut workers = WORKERS.lock().unwrap_or_else(PoisonError::into_inner);
    workers.retain(|(_, worker)| !worker.has_ended());
    if let Some((_, worker)) = workers.iter().find(|(path, _)| path == root) {
        return (worker.clone(), false);
    }
    let worker = spawn();
    workers.push((root.to_path_buf(), worker.clone()));
    (worker, true)
}

impl Worker {
    fn has_ended(&self) -> bool {
        self.alive.strong_count() == 0
    }
}

/// The search of one drive.
struct Search {
    root: PathBuf,
    /// Its thread, or until that can start, the one of another search. As long as that one
    /// gets answers, it is worth waiting.
    worker: Option<Worker>,
    is_own: bool,
    started: Instant,
    /// Answers so far, and when the last one was noticed.
    answers: u64,
    answered: Instant,
}

impl Search {
    fn new(root: PathBuf, now: Instant) -> Self {
        Self {
            root,
            worker: None,
            is_own: false,
            started: now,
            answers: 0,
            answered: now,
        }
    }

    /// Starts the thread if no other one searches the drive.
    fn start(&mut self, now: Instant, spawn: impl FnOnce(&Path) -> Worker) {
        if self.is_own {
            return;
        }
        let (worker, is_own) = worker_for(&self.root, || spawn(&self.root));
        self.worker = Some(worker);
        self.is_own = is_own;
        if is_own {
            (self.started, self.answers, self.answered) = (now, 0, now);
        }
    }

    /// Whether everything of the drive is found.
    fn is_done(&self) -> bool {
        self.is_own && self.worker.as_ref().is_some_and(Worker::has_ended)
    }

    /// Whether the drive has taken too long.
    fn is_late(&mut self, now: Instant, limits: Limits) -> bool {
        if let Some(worker) = &self.worker {
            let answers = worker.watch.answers.load(Ordering::Relaxed);
            if answers != self.answers {
                self.answers = answers;
                self.answered = now;
            }
        }
        now.saturating_duration_since(self.answered) >= limits.silence
            || now.saturating_duration_since(self.started) >= limits.total
    }

    /// Lets the thread end by itself.
    fn give_up(self) {
        if let Some(worker) = self.worker.filter(|_| self.is_own) {
            worker.watch.stopped.store(true, Ordering::Relaxed);
        }
    }
}

/// [`find_backups`] in `roots` with the parts that tests replace.
fn search<S>(
    roots: Vec<PathBuf>,
    limits: Limits,
    clock: &dyn Fn() -> Instant,
    cancel: &CancellationToken,
    scan: S,
) -> Vec<FoundBackup>
where
    S: Fn(&Path, &Arc<Watch>, &mut dyn FnMut(FoundBackup)) -> io::Result<()>,
    S: Send + Sync + 'static,
{
    let scan = Arc::new(scan);
    let (sender, receiver) = mpsc::channel();
    let start = clock();
    let mut searches: Vec<Search> = roots.into_iter().map(|r| Search::new(r, start)).collect();
    let mut found = Vec::new();
    while !cancel.is_cancelled() {
        let now = clock();
        for search in &mut searches {
            search.start(now, |root| spawn(root, &scan, &sender));
        }
        let (running, ended): (Vec<_>, Vec<_>) =
            searches.into_iter().partition(|search| !search.is_done());
        drop(ended);
        // After the check above: a thread sends everything before it ends.
        receive_all(&receiver, &mut found);
        searches = Vec::with_capacity(running.len());
        for mut search in running {
            if search.is_late(now, limits) {
                search.give_up();
            } else {
                searches.push(search);
            }
        }
        if searches.is_empty() {
            break;
        }
        found.extend(receiver.recv_timeout(TICK));
    }
    searches.into_iter().for_each(Search::give_up);
    receive_all(&receiver, &mut found);
    found.sort_by(|a, b| {
        let key = |backup: &FoundBackup| Reverse(backup.finished_at);
        key(a).cmp(&key(b)).then_with(|| a.path.cmp(&b.path))
    });
    found
}

/// Takes what has arrived, without waiting.
fn receive_all(receiver: &Receiver<FoundBackup>, found: &mut Vec<FoundBackup>) {
    found.extend(receiver.try_iter());
}

fn spawn<S>(root: &Path, scan: &Arc<S>, sender: &Sender<FoundBackup>) -> Worker
where
    S: Fn(&Path, &Arc<Watch>, &mut dyn FnMut(FoundBackup)) -> io::Result<()>,
    S: Send + Sync + 'static,
{
    let watch = Arc::new(Watch::default());
    let token = Arc::new(());
    let worker = Worker {
        watch: Arc::clone(&watch),
        alive: Arc::downgrade(&token),
    };
    let (root, scan, sender) = (root.to_path_buf(), Arc::clone(scan), sender.clone());
    // Without a thread the token is dropped here, and the drive counts as searched.
    let _ = thread::Builder::new()
        .name("find-backups".to_owned())
        .spawn(move || {
            let _token = token;
            // An error only says that the search was given up.
            let _ = scan(&root, &watch, &mut |backup| {
                let _ = sender.send(backup);
            });
        });
    worker
}

#[cfg(test)]
mod tests;
