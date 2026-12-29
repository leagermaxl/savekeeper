//! The question before a scan sends data to an AI outside of this computer (SPEC-11 §4.12).

use async_trait::async_trait;
use serde::Serialize;
use sk_engine::{CloudConfirmation, RequestPreview};
use sk_llm::{ANTHROPIC_ENDPOINT, ANTHROPIC_PROVIDER};
use specta::Type;
use tauri::{AppHandle, Manager, Runtime, Url};
use tauri_specta::Event;
use tokio::sync::oneshot;

use super::JobId;
use crate::events::CloudConfirmationAsked;
use crate::state::AppState;

/// What would be sent and where.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct CloudConfirmationDto {
    /// The scan that asks.
    pub job: JobId,
    /// `anthropic` or `openai_compat`, or `ollama` on another computer.
    pub provider: String,
    /// The model.
    pub model: String,
    /// The computer that gets the data.
    pub host: String,
    /// At most this many folders.
    pub item_count: u32,
    /// Folders that go with the beginning of their files.
    pub peek_count: u32,
    /// At most this many bytes.
    pub total_bytes: u64,
    /// `None` if the price is not known.
    pub est_cost_usd: Option<f64>,
    /// Up to 3 folders exactly as they are sent.
    pub sample: Vec<serde_json::Value>,
    /// The next scans may go without the question. `false` if the AI of this scan is not the one
    /// from the settings.
    pub can_remember: bool,
}

impl CloudConfirmationDto {
    fn new(job: JobId, preview: &RequestPreview, local_endpoint: &str, can_remember: bool) -> Self {
        let count = |count| u32::try_from(count).unwrap_or(u32::MAX);
        let endpoint = if preview.provider == ANTHROPIC_PROVIDER {
            ANTHROPIC_ENDPOINT
        } else {
            local_endpoint
        };
        Self {
            job,
            provider: preview.provider.clone(),
            model: preview.model.clone(),
            host: host(endpoint),
            item_count: count(preview.item_count),
            peek_count: count(preview.peek_count),
            total_bytes: preview.total_bytes_to_send,
            est_cost_usd: preview.est_cost_usd,
            sample: preview.sample.clone(),
            can_remember,
        }
    }
}

/// The computer of an address. An address without one is shown as it is.
fn host(endpoint: &str) -> String {
    let endpoint = endpoint.trim();
    Url::parse(endpoint)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| endpoint.to_owned())
}

/// A scan that waits for the answer.
pub(super) struct PendingConfirmation {
    pub dto: CloudConfirmationDto,
    pub answer: oneshot::Sender<bool>,
}

/// Asks the page on behalf of the scan `job`.
pub(super) struct CloudQuestion<R: Runtime> {
    pub app: AppHandle<R>,
    pub job: JobId,
    /// `llm.local.endpoint` of this scan.
    pub local_endpoint: String,
    /// See [`CloudConfirmationDto::can_remember`].
    pub can_remember: bool,
}

#[async_trait]
impl<R: Runtime> CloudConfirmation for CloudQuestion<R> {
    async fn confirm(&self, preview: &RequestPreview) -> bool {
        let confirmation =
            CloudConfirmationDto::new(self.job, preview, &self.local_endpoint, self.can_remember);
        // First the state: the page may answer as soon as it knows.
        let answer = self
            .app
            .state::<AppState>()
            .jobs
            .ask_about_cloud(confirmation.clone());
        if let Err(error) = (CloudConfirmationAsked { confirmation }).emit(&self.app) {
            // The page can still get the question with `get_cloud_confirmation`.
            tracing::error!(job = %self.job, %error, "the page got no question about the cloud");
        }
        crate::window::attract_attention(&self.app);
        // Nobody can answer any more: the scan has been stopped.
        answer.await.unwrap_or(false)
    }
}

#[cfg(test)]
#[path = "cloud_tests.rs"]
pub(super) mod tests;
