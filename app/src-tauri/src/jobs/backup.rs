//! The backup job (SPEC-11 §4.1, §4.14): it stops for the files that other programs hold and
//! asks the user.

use std::future::Future;
use std::path::PathBuf;

use sk_backup::{abort, begin, finalize, retry_locked, BackupError, BackupRequest, BackupSession};
use sk_core::events::{EventSink, ThrottledSink};
use sk_core::CancellationToken;
use sk_engine::BackupJob;
use tauri::{AppHandle, Manager, Runtime};
use tauri_specta::Event;
use tokio::runtime::Handle;
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::JoinError;

use super::locked::{by_app, Answer, LockedRetryDto};
use super::{JobContext, JobError, JobId, JobKind, JobSpec};
use crate::backup_result::{BackupEnded, BackupOutcome};
use crate::error::CmdError;
use crate::events::{BackupFinished, BackupLocked};
use crate::journal::BackupEnd;
use crate::state::AppState;

/// Starts the backup `request` of `backup`, or answers `busy`.
///
/// However it ends, its result is in [`Jobs`](super::Jobs) and has been sent to the page before
/// `sk://job-finished`.
pub fn start<R: Runtime>(
    app: &AppHandle<R>,
    backup: BackupJob,
    request: BackupRequest,
) -> Result<JobId, CmdError> {
    let spec = JobSpec {
        kind: JobKind::Backup,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let app_in_job = app.clone();
    super::start(app, spec, move |job| run(app_in_job, backup, request, job))
}

async fn run<R: Runtime>(
    app: AppHandle<R>,
    backup: BackupJob,
    request: BackupRequest,
    JobContext { id, events, cancel }: JobContext,
) -> Result<(), JobError> {
    let (sender, mut received) = unbounded_channel();
    let throttled = ThrottledSink::new(events);
    let runtime = Handle::current();
    // Not `cancel` itself: that would mean that the user has stopped the backup.
    let stop = cancel.child_token();
    let writer = Writer {
        app: app.clone(),
        id,
        target: request.target.parent_dir.clone(),
        cancel: stop.clone(),
    };
    let write = async move {
        // It copies files without yielding, and the session never leaves this thread.
        let mut work = tokio::task::spawn_blocking(move || {
            runtime.block_on(writer.write(backup, request, sender))
        });
        let result = loop {
            tokio::select! {
                Some(event) = received.recv() => throttled.send(event),
                result = &mut work => break result,
            }
        };
        while let Ok(event) = received.try_recv() {
            throttled.send(event);
        }
        throttled.flush();
        result.unwrap_or_else(|error| crashed(id, &error))
    };
    end(&app, id, &stop, write).await
}

/// Tells how `write` has ended, even if it crashed; then `stop` ends what it has started.
async fn end<R: Runtime>(
    app: &AppHandle<R>,
    id: JobId,
    stop: &CancellationToken,
    write: impl Future<Output = BackupEnded> + Send + 'static,
) -> Result<(), JobError> {
    let ended = tokio::spawn(write).await.unwrap_or_else(|error| {
        // Whatever is still writing must not go on without anybody who listens.
        stop.cancel();
        crashed(id, &error)
    });
    finish(app, id, ended)
}

fn crashed(id: JobId, error: &JoinError) -> BackupEnded {
    // The session was dropped, and its unfinished files with it.
    tracing::error!(job = %id, %error, "the backup crashed");
    BackupEnded::without_result(Some(CmdError::new("scan_internal")))
}

/// Puts the result where the page and the Journal find it.
fn finish<R: Runtime>(
    app: &AppHandle<R>,
    id: JobId,
    mut ended: BackupEnded,
) -> Result<(), JobError> {
    let state = app.state::<AppState>();
    let result = &mut ended.dto;
    if let (BackupOutcome::Failed, Some(error)) = (result.outcome, &mut result.error) {
        let end = BackupEnd::Failed(error.clone());
        error.journal_id = Some(state.journal.backup_ended(id, end));
    } else if result.not_saved_total > 0 {
        let end = BackupEnd::NotSaved {
            findings: result.not_saved_total,
            has_report: result.has_report,
        };
        state.journal.backup_ended(id, end);
    }
    let result = result.clone();
    state.jobs.backup_ended(id, ended);
    let end = match (result.outcome, &result.error) {
        (BackupOutcome::Cancelled, _) => Err(JobError::Cancelled),
        (_, Some(error)) => Err(JobError::Failed(error.clone())),
        (_, None) => Ok(()),
    };
    emit(app, &BackupFinished { job: id, result });
    end
}

/// Writes one backup.
struct Writer<R: Runtime> {
    app: AppHandle<R>,
    id: JobId,
    /// The folder of the backup.
    target: PathBuf,
    cancel: CancellationToken,
}

impl<R: Runtime> Writer<R> {
    async fn write(
        self,
        backup: BackupJob,
        request: BackupRequest,
        events: EventSink,
    ) -> BackupEnded {
        let context = backup.context(events, self.cancel.clone());
        // It has the password too.
        drop(backup);
        let mut session = match begin(request, &context).await {
            Ok(session) => session,
            Err(error) => return BackupEnded::stopped(error, &self.target),
        };
        let mut retried = None;
        while !session.locked().is_empty() {
            match self.ask(&session, retried).await {
                Some(Answer::Retry) => match retry_locked(&mut session, &context).await {
                    Ok(outcome) => retried = Some(outcome.into()),
                    Err(error) => return self.give_up(error, session),
                },
                Some(Answer::Finish) => break,
                None => return self.give_up(BackupError::Cancelled { partial: None }, session),
            }
        }
        match finalize(session, &context).await {
            Ok(result) => BackupEnded::finished(result),
            Err(error) => BackupEnded::stopped(error, &self.target),
        }
    }

    /// Asks about the locked files and waits as long as it takes. `None` if the user stops the
    /// backup instead.
    async fn ask(
        &self,
        session: &BackupSession,
        retried: Option<LockedRetryDto>,
    ) -> Option<Answer> {
        let apps = by_app(&session.locked());
        let jobs = &self.app.state::<AppState>().inner().jobs;
        // First the state: the page may answer as soon as it knows.
        let answer = jobs.wait_for_answer(self.id, apps.clone());
        let locked = BackupLocked {
            job: self.id,
            apps,
            retried,
        };
        emit(&self.app, &locked);
        crate::window::attract_attention(&self.app);
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => None,
            answer = answer => answer.ok(),
        }
    }

    /// Ends the session after `error`, which has left it open. Its files are removed: they are
    /// not a backup yet.
    fn give_up(&self, error: BackupError, session: BackupSession) -> BackupEnded {
        let removed = abort(session, false);
        // What the error says is kept has just been removed.
        let ended = BackupEnded::stopped(error, &self.target).without_output();
        match removed {
            Err(BackupError::Cleanup { paths, .. }) => ended.with_leftovers(paths),
            _ => ended,
        }
    }
}

fn emit<R: Runtime, E: Event + serde::Serialize + Clone>(app: &AppHandle<R>, event: &E) {
    if let Err(error) = event.emit(app) {
        tracing::error!(event = E::NAME, %error, "the page got no news of the backup");
    }
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
