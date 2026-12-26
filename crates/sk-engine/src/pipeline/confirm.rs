//! The question before a cloud classification (SPEC-01 §4.4, SPEC-08 §4.8,
//! FR-08-05): the UI shows the preview, the user agrees or not.

use std::sync::Arc;

use async_trait::async_trait;
use sk_llm::RequestPreview;
use tokio::task::JoinSet;

use super::{Run, ScanPipeline};

/// Consent of the user to send data off the machine (SPEC-08 FR-08-05).
#[async_trait]
pub trait CloudConfirmation: Send + Sync {
    /// `true`: send exactly what `preview` describes; `false`: send nothing.
    ///
    /// Called at most once per scan, only when something would be sent. The
    /// wait has no time limit; cancelling the scan drops the future.
    async fn confirm(&self, preview: &RequestPreview) -> bool;
}

impl ScanPipeline {
    /// Asks `confirmation` before data leaves the machine (SPEC-08 §4.8).
    /// Without it such a classification is declined.
    pub fn with_cloud_confirmation(mut self, confirmation: Arc<dyn CloudConfirmation>) -> Self {
        self.llm.confirmation = Some(confirmation);
        self
    }

    /// The answer to `preview`; `false` without a hook. The hook runs in a
    /// task: its panic is a refusal, not the end of the scan, and dropping
    /// this future (cancellation of the scan) aborts it. The computer may
    /// sleep while the hook waits.
    pub(super) async fn cloud_confirmed(&self, preview: RequestPreview, run: &Run<'_>) -> bool {
        let Some(confirmation) = self.llm.confirmation.clone() else {
            return false;
        };
        let mut task = JoinSet::new();
        task.spawn(async move { confirmation.confirm(&preview).await });
        match run.awake.paused(task.join_next()).await {
            Some(Ok(answer)) => answer,
            Some(Err(error)) => {
                tracing::error!(%error, "cloud confirmation failed, nothing is sent");
                false
            }
            None => false,
        }
    }
}
