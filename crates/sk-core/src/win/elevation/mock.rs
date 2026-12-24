//! A broker without processes, for tests of other crates (SPEC-14 §4.5.3).

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;

use super::{ElevatedOutcome, ElevatedTask, ElevationBroker, ElevationError};
use crate::events::EventSink;
use crate::CancellationToken;

/// [`ElevationBroker`] that records the tasks and returns prepared results in order.
///
/// Nothing is started and no file is touched. Without a prepared result a task is
/// [`ElevationError::Unsupported`].
#[derive(Debug, Default)]
pub struct MockBroker {
    results: Mutex<VecDeque<Result<ElevatedOutcome, ElevationError>>>,
    tasks: Mutex<Vec<ElevatedTask>>,
}

impl MockBroker {
    /// A broker with no prepared results.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the result of the next task that has none yet.
    #[must_use]
    pub fn with_result(self, result: Result<ElevatedOutcome, ElevationError>) -> Self {
        lock(&self.results).push_back(result);
        self
    }

    /// The tasks received so far.
    pub fn tasks(&self) -> Vec<ElevatedTask> {
        lock(&self.tasks).clone()
    }
}

#[async_trait]
impl ElevationBroker for MockBroker {
    async fn run(
        &self,
        task: ElevatedTask,
        _events: EventSink,
        cancel: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError> {
        lock(&self.tasks).push(task);
        if cancel.is_cancelled() {
            return Err(ElevationError::Cancelled);
        }
        lock(&self.results)
            .pop_front()
            .unwrap_or(Err(ElevationError::Unsupported))
    }
}

/// The data stays valid even if another thread panicked while holding the lock.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn returns_results_in_order_and_records_tasks() {
        let outcome = ElevatedOutcome {
            exit_code: 0,
            stdout_tail: "ok".to_owned(),
            files: vec!["a.inf".into()],
        };
        let broker = MockBroker::new()
            .with_result(Ok(outcome.clone()))
            .with_result(Err(ElevationError::Denied));
        let task = ElevatedTask::ExportDrivers {
            out_dir: "out".into(),
        };
        let (events, _rx) = tokio::sync::mpsc::unbounded_channel();
        let run = |cancel| broker.run(task.clone(), events.clone(), cancel);

        assert_eq!(run(CancellationToken::new()).await, Ok(outcome));
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert_eq!(run(cancelled).await, Err(ElevationError::Cancelled));
        assert_eq!(
            run(CancellationToken::new()).await,
            Err(ElevationError::Denied)
        );
        assert_eq!(
            run(CancellationToken::new()).await,
            Err(ElevationError::Unsupported)
        );
        assert_eq!(broker.tasks(), vec![task; 4]);
    }
}
