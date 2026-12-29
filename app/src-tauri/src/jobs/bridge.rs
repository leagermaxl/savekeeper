//! Runs a job and tells the page about it (SPEC-11 §4.2, §4.3).

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use sk_core::events::{Event, EventSink};
use sk_core::CancellationToken;
use tauri::{AppHandle, Manager, Runtime};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::sync::Notify;
use tokio::task::JoinError;

use super::feed::Feed;
use super::{JobId, JobKind, Jobs};
use crate::error::CmdError;
use crate::events::{JobEvent, JobFinished, JobOutcome};
use crate::journal::Journal;
use crate::progress::ScanProgress;
use crate::state::AppState;

/// A job to start.
pub struct JobSpec {
    /// What it does: that decides which jobs may run beside it.
    pub kind: JobKind,
    /// For scans.
    pub progress: Option<ScanProgress>,
    /// What the page is told if the job panics.
    pub crashed: CmdError,
}

/// What the work of a job gets.
pub struct JobContext {
    /// The job.
    pub id: JobId,
    /// Goes to the page as `sk://event`.
    pub events: EventSink,
    /// Cancelled when the user stops the job.
    pub cancel: CancellationToken,
}

/// Why the work of a job has no result.
#[derive(Debug)]
pub enum JobError {
    /// The user stopped it.
    Cancelled,
    /// It failed.
    Failed(CmdError),
}

/// Runs `work` in the background, or answers `busy`.
///
/// The work puts its result into [`AppState`] by itself before it returns. Then the job no
/// longer blocks others, and only after that the page gets `sk://job-finished`, the last event
/// of the job.
pub fn start<R, W, F>(app: &AppHandle<R>, spec: JobSpec, work: W) -> Result<JobId, CmdError>
where
    R: Runtime,
    W: FnOnce(JobContext) -> F + Send + 'static,
    F: Future<Output = Result<(), JobError>> + Send + 'static,
{
    let begun = app
        .state::<AppState>()
        .jobs
        .begin(spec.kind, spec.progress)?;
    let id = begun.id;
    app.state::<AppState>().journal.job_started(id, spec.kind);
    let (events, received) = unbounded_channel();
    let context = JobContext {
        id,
        events,
        cancel: begun.cancel.clone(),
    };
    let bridge = Bridge {
        app: app.clone(),
        id,
        cancel: begun.cancel.clone(),
        changed: begun.changed,
        crashed: spec.crashed,
        kind: spec.kind,
    };
    let work = async move {
        for ended in begun.wait_for {
            tokio::select! {
                () = begun.cancel.cancelled() => return Err(JobError::Cancelled),
                () = ended.cancelled() => {}
            }
        }
        work(context).await
    };
    let bridge = Arc::new(bridge);
    tauri::async_runtime::spawn(async move {
        // A task of its own: if the bridge panics, somebody still has to end the job.
        if let Err(error) = tokio::spawn(Arc::clone(&bridge).run(received, work)).await {
            bridge.crashed(&error);
        }
    });
    Ok(id)
}

/// Between a job and the page.
struct Bridge<R: Runtime> {
    app: AppHandle<R>,
    id: JobId,
    cancel: CancellationToken,
    changed: Arc<Notify>,
    crashed: CmdError,
    kind: JobKind,
}

impl<R: Runtime> Bridge<R> {
    async fn run(
        self: Arc<Self>,
        mut events: UnboundedReceiver<Event>,
        work: impl Future<Output = Result<(), JobError>> + Send + 'static,
    ) {
        // A task of its own: its panic does not end the bridge.
        let mut work = tokio::spawn(work);
        let mut feed = Feed::default();
        let result = loop {
            let wake = self.show_progress(&mut feed);
            crate::taskbar::update(&self.app);
            tokio::select! {
                result = &mut work => break result,
                Some(event) = events.recv() => self.relay(event),
                () = self.changed.notified() => {}
                () = sleep_until(wake) => {}
            }
        };
        // A blocking thread may still hold the sender for a moment after a cancellation:
        // take what has come, do not wait for more.
        events.close();
        while let Ok(event) = events.try_recv() {
            self.relay(event);
            self.show_progress(&mut feed);
        }
        drop(events);

        let (outcome, error) = self.outcome(result);
        self.jobs(|jobs| jobs.end(self.id, error.as_ref(), Instant::now()));
        if error.is_some() {
            self.show_progress(&mut feed);
        }
        let error = self.journal().job_ended(self.kind, error);
        self.finished(outcome, error);
    }

    /// The last event of the job. The user who has left for another window learns from the
    /// taskbar that a scan or a backup is over (SPEC-11 §4.18).
    fn finished(&self, outcome: JobOutcome, error: Option<CmdError>) {
        self.emit(&JobFinished {
            job: self.id,
            kind: self.kind,
            outcome,
            error,
        });
        crate::taskbar::update(&self.app);
        if matches!(self.kind, JobKind::Scan | JobKind::Backup) && outcome != JobOutcome::Cancelled
        {
            crate::window::attract_attention(&self.app);
        }
    }

    /// Ends the job after a panic of [`Self::run`], unless the panic came after the end.
    fn crashed(&self, error: &JoinError) {
        tracing::error!(job = %self.id, %error, "the bridge crashed");
        self.cancel.cancel();
        let error = Some(self.crashed.clone());
        if self.jobs(|jobs| jobs.end(self.id, error.as_ref(), Instant::now())) {
            let error = self.journal().job_ended(self.kind, error);
            self.finished(JobOutcome::Error, error);
        }
    }

    /// What `result` of the work means for the page. Texts of errors go only to the log, which
    /// is anonymized.
    fn outcome(
        &self,
        result: Result<Result<(), JobError>, JoinError>,
    ) -> (JobOutcome, Option<CmdError>) {
        let error = match result {
            // Also when the user stopped it too late: the result is there.
            Ok(Ok(())) => return (JobOutcome::Ok, None),
            Ok(Err(JobError::Cancelled)) => return (JobOutcome::Cancelled, None),
            Ok(Err(JobError::Failed(error))) => error,
            Err(error) => {
                tracing::error!(job = %self.id, %error, "the job crashed");
                self.crashed.clone()
            }
        };
        if self.cancel.is_cancelled() {
            // The user did not want the result any more.
            return (JobOutcome::Cancelled, None);
        }
        (JobOutcome::Error, Some(error))
    }

    /// Passes an event of the engine to the page, a message to the Journal too.
    fn relay(&self, event: Event) {
        self.jobs(|jobs| jobs.apply(self.id, &event, Instant::now()));
        if let Event::Issue { issue } = &event {
            self.journal().issue(self.id, self.kind, issue);
        }
        self.emit(&JobEvent {
            job: self.id,
            kind: self.kind,
            event,
        });
    }

    /// Sends the progress if it is time to. Returns when to look again if nothing happens.
    fn show_progress(&self, feed: &mut Feed) -> Option<Instant> {
        let now = Instant::now();
        let (snapshot, slow_at) = self.jobs(|jobs| jobs.progress(self.id, now))?;
        match feed.due(&snapshot, now) {
            Some(due) if due <= now => {
                self.emit(&snapshot);
                feed.sent(snapshot, now);
                slow_at
            }
            due => due.into_iter().chain(slow_at).min(),
        }
    }

    fn jobs<T>(&self, read: impl FnOnce(&Jobs) -> T) -> T {
        read(&self.app.state::<AppState>().jobs)
    }

    fn journal(&self) -> &Journal {
        &self.app.state::<AppState>().inner().journal
    }

    fn emit<E: tauri_specta::Event + serde::Serialize + Clone>(&self, event: &E) {
        if let Err(error) = event.emit(&self.app) {
            tracing::error!(job = %self.id, event = E::NAME, %error, "the page got no event");
        }
    }
}

/// Never ends without a time.
async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}
