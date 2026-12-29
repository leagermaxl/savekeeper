//! The scan job (SPEC-11 §4.3).

use std::sync::Arc;
use std::time::Instant;

use sk_core::config::{Config, DataDir};
use sk_engine::{EngineError, ScanOptions, ScanPipeline};
use tauri::{AppHandle, Manager, Runtime};

use super::cloud::CloudQuestion;
use super::{JobError, JobId, JobKind, JobSpec};
use crate::error::CmdError;
use crate::progress::ScanProgress;
use crate::selection::recommended;
use crate::state::AppState;

/// Starts a scan, or answers `busy`. Its report becomes the open one, with the recommended
/// findings selected; a scan that was stopped or failed leaves the open report alone.
pub fn start<R: Runtime>(app: &AppHandle<R>, options: ScanOptions) -> Result<JobId, CmdError> {
    start_with(app, options, |pipeline| pipeline)
}

/// [`start`] with a pipeline changed by `adjust` (tests: fake collectors).
fn start_with<R: Runtime>(
    app: &AppHandle<R>,
    options: ScanOptions,
    adjust: impl FnOnce(ScanPipeline) -> ScanPipeline + Send + 'static,
) -> Result<JobId, CmdError> {
    let state = app.state::<AppState>();
    let data = state.data_dir.clone()?;
    // Every scan gets a pipeline of its own, with the config of this moment.
    let mut config = state.config();
    // A consent is only for the AI from the settings (SPEC-08 §4.8): a scan with another one asks
    // in any case. Only the copy of this scan changes.
    let can_remember = options.llm == config.llm.mode;
    if !can_remember {
        Arc::make_mut(&mut config).llm.confirm_cloud_each_scan = true;
    }
    let spec = JobSpec {
        kind: JobKind::Scan,
        progress: Some(ScanProgress::new(&options, Instant::now())),
        crashed: CmdError::new("scan_internal"),
    };
    let app_in_job = app.clone();
    super::start(app, spec, move |job| async move {
        let question = CloudQuestion {
            app: app_in_job.clone(),
            job: job.id,
            local_endpoint: config.llm.local.endpoint.clone(),
            can_remember,
        };
        let pipeline = pipeline(config, &data).with_cloud_confirmation(Arc::new(question));
        let report = adjust(pipeline)
            .run(options, job.events, job.cancel)
            .await
            .map_err(failure)?;
        let selection = recommended(&report);
        app_in_job
            .state::<AppState>()
            .open_report(report, selection);
        Ok(())
    })
}

/// The pipeline of one scan. Unless it gets a `CloudConfirmation`, nothing goes to a cloud that
/// the user wants to be asked about.
pub(super) fn pipeline(config: Arc<Config>, data: &DataDir) -> ScanPipeline {
    ScanPipeline::new(config)
        .with_scans_dir(data.scans())
        .with_rules_dir(data.rules())
        .with_data_dir(data.root.clone())
        .with_app_version(sk_core::version::full().to_owned())
}

/// The reason for the user (SPEC-11 §4.18). The text of the error goes only to the log.
fn failure(error: EngineError) -> JobError {
    if let EngineError::Cancelled = error {
        return JobError::Cancelled;
    }
    tracing::error!(%error, "the scan failed");
    JobError::Failed(match error {
        EngineError::Environment(_) => CmdError::new("scan_environment"),
        _ => CmdError::new("scan_internal"),
    })
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
