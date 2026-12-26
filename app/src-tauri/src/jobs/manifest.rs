//! The update of the game database (SPEC-11 §4.16).

use sk_games::{GamesError, ManifestStore, UpdateOutcome};
use tauri::{AppHandle, Manager, Runtime};
use tauri_specta::Event;

use super::{JobContext, JobError, JobId, JobKind, JobSpec};
use crate::error::CmdError;
use crate::events::{ManifestOutcome, ManifestUpdated};
use crate::state::AppState;

/// Downloads the database if there is a newer one, or answers `busy`. A scan that starts
/// meanwhile stops the update and waits for its end: both write the same file.
pub fn start<R: Runtime>(app: &AppHandle<R>) -> Result<JobId, CmdError> {
    let state = app.state::<AppState>();
    let data = state.data_dir.clone()?;
    let store = ManifestStore::new(&state.config(), &data.root);
    let spec = JobSpec {
        kind: JobKind::Manifest,
        progress: None,
        crashed: CmdError::new("manifest_failed").with_arg("reason", "panic"),
    };
    let app_in_job = app.clone();
    super::start(app, spec, move |job| async move {
        let (outcome, result) = update(&store, &job).await;
        let event = ManifestUpdated {
            job: job.id,
            outcome,
        };
        if let Err(error) = event.emit(&app_in_job) {
            tracing::error!(%error, "the page got no news of the game database");
        }
        result
    })
}

/// The outcome for the page and for the job.
async fn update(
    store: &ManifestStore,
    job: &JobContext,
) -> (ManifestOutcome, Result<(), JobError>) {
    let reason = match store.update_or_cancel(false, &job.cancel).await {
        Ok(UpdateOutcome::Updated { games }) => {
            let games = u32::try_from(games).unwrap_or(u32::MAX);
            return (ManifestOutcome::Updated { games }, Ok(()));
        }
        Ok(UpdateOutcome::NotModified) => return (ManifestOutcome::NotModified, Ok(())),
        Ok(UpdateOutcome::Failed { reason, .. }) => reason,
        Err(GamesError::Cancelled) => {
            return (ManifestOutcome::Cancelled, Err(JobError::Cancelled));
        }
        Err(error) => error.to_string(),
    };
    if job.cancel.is_cancelled() {
        return (ManifestOutcome::Cancelled, Err(JobError::Cancelled));
    }
    let error = CmdError::new("manifest_failed").with_arg("reason", &*reason);
    (
        ManifestOutcome::Failed { reason },
        Err(JobError::Failed(error)),
    )
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
