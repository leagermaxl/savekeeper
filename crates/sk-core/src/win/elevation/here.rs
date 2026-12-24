//! A task of an already elevated program runs in this process (SPEC-14 §4.5.1).

use std::sync::Arc;

use async_trait::async_trait;
use tokio::sync::mpsc;
use tokio::time::sleep;

use super::broker::{limited, protocol, refused, report};
use super::exec::{self, TaskError};
use super::os::{self, Caller};
use super::staging::Note;
use super::watchdog::{Cleanup, GRACE, REMOVE_LIMIT, RESERVE, SETUP_LIMIT};
use super::{
    guard, AlreadyElevatedBroker, ElevatedOutcome, ElevatedTask, ElevationBroker, ElevationError,
    EXIT_FAILED,
};
use crate::events::{EventSink, LogLevel};
use crate::CancellationToken;

#[async_trait]
impl ElevationBroker for AlreadyElevatedBroker {
    async fn run(
        &self,
        task: ElevatedTask,
        events: EventSink,
        cancel: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError> {
        if !os::is_elevated() {
            return Err(ElevationError::Unsupported);
        }
        run_here(&task, &events, &cancel).await
    }
}

/// Checks and runs a task in this process, on its own behalf. If a file call does not come
/// back, its thread is given up and the rest is cleaned up.
pub(super) async fn run_here(
    task: &ElevatedTask,
    events: &EventSink,
    cancel: &CancellationToken,
) -> Result<ElevatedOutcome, ElevationError> {
    let caller = Arc::new(Caller::current().map_err(|e| protocol("own process", &e))?);
    let check = {
        let (task, caller) = (task.clone(), Arc::clone(&caller));
        tokio::task::spawn_blocking(move || {
            let exe = caller.image().map_err(|e| protocol("own exe", &e))?;
            let data_dirs = guard::data_dirs(&caller, &exe);
            guard::prepare(&task, &caller, &data_dirs).map_err(|r| refused(&r))
        })
    };
    let prepared = limited(check, SETUP_LIMIT, cancel).await?;

    let cleanup = Cleanup::default();
    let (progress, mut received) = mpsc::unbounded_channel();
    let work = exec::execute(prepared, &caller, cancel, &cleanup, progress);
    // Ends when `execute` drops the sender.
    let forward = async {
        while let Some(note) = received.recv().await {
            match note {
                Note::Progress(text) => report(events, LogLevel::Info, &text),
                Note::Log(text) => tracing::warn!("elevated task: {text}"),
            }
        }
    };
    let stuck = async {
        tokio::select! {
            () = sleep(exec::timeout(task) + RESERVE) => ElevationError::Timeout,
            () = async { cancel.cancelled().await; sleep(GRACE).await } => ElevationError::Cancelled,
        }
    };
    let result = tokio::select! {
        biased;
        (result, ()) = async { tokio::join!(work, forward) } => result,
        error = stuck => {
            let forced = tokio::task::spawn_blocking(move || cleanup.force(REMOVE_LIMIT)).await;
            if let Ok(Err(text)) = forced {
                tracing::warn!("elevated task: the staging folder is left behind: {text}");
            }
            return Err(error);
        }
    };
    result.map_err(|error| match error {
        TaskError::Refused(refusal) => refused(&refusal),
        TaskError::Cancelled => ElevationError::Cancelled,
        TaskError::Failed(message) => ElevationError::HelperFailed {
            code: i32::from(EXIT_FAILED),
            message,
        },
    })
}
