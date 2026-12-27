//! Measuring a folder of the user, «Add folder…» (SPEC-11 §4.1, §4.13).

use std::path::Path;

use sk_core::env::{Environment, KnownFolder};
use sk_core::error::{CollectorError, EngineError};
use sk_core::path::starts_with_ci;
use sk_engine::ScanPipeline;
use sk_scan::RealFs;
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, Manager, Runtime};
use tauri_specta::Event;

use super::{JobError, JobId, JobKind, JobSpec};
use crate::error::CmdError;
use crate::events::UserFinding;
use crate::folders;
use crate::open_report::EditError;
use crate::state::AppState;

/// Measures `folder` and puts it into the open report, selected. Answers `no_report`,
/// `folder_not_allowed` or `busy`; that the folder cannot be read is known only later, because
/// it may be on a computer that does not answer.
///
/// The folder gets into the report it was chosen for. If another one is open by then, the job
/// ends as if it was cancelled.
pub async fn start<R: Runtime>(app: &AppHandle<R>, folder: &str) -> Result<JobId, CmdError> {
    start_with(app, folder, |pipeline| pipeline, add_programs).await
}

/// [`start`] with a pipeline changed by `adjust`, and with the programs from `enrich` (tests:
/// nothing of this computer).
async fn start_with<R: Runtime>(
    app: &AppHandle<R>,
    folder: &str,
    adjust: impl FnOnce(ScanPipeline) -> ScanPipeline,
    enrich: impl FnOnce(&mut Environment) + Send + 'static,
) -> Result<JobId, CmdError> {
    let state = app.state::<AppState>();
    let report = state.report().ok_or_else(|| CmdError::new("no_report"))?;
    let scan = report.scan_id;
    let folder = folders::absolute(folder)?;
    let data = state.data_dir.clone()?;
    let env = state.env().await?;
    if !is_allowed(&folder, &env, &data.root) {
        return Err(CmdError::new("folder_not_allowed"));
    }
    let pipeline = adjust(super::scan::pipeline(state.config(), &data));
    let spec = JobSpec {
        kind: JobKind::AddFolder,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let app_in_job = app.clone();
    super::start(app, spec, move |job| async move {
        // As in a scan: what is installed helps to tell what the folder belongs to.
        let mut env = Environment::clone(&env);
        let enriched = spawn_blocking(move || {
            enrich(&mut env);
            env
        });
        let env = tokio::select! {
            () = job.cancel.cancelled() => return Err(JobError::Cancelled),
            env = enriched => env.map_err(crashed)?,
        };
        let finding = pipeline
            .evaluate_single(folder, &env, job.cancel.clone())
            .await
            .map_err(failure)?;
        let edited = app_in_job
            .state::<AppState>()
            .edit_report(scan, &job.cancel, move |report, selection| {
                pipeline.insert_user_finding(report, selection, finding.clone(), &env)
            })
            .await;
        let outcome = edited.map_err(|error| match error {
            EditError::Cancelled | EditError::NotOpen => JobError::Cancelled,
            EditError::Crashed => JobError::Failed(CmdError::new("scan_internal")),
        })?;
        let event = UserFinding {
            job: job.id,
            outcome: outcome.into(),
        };
        if let Err(error) = event.emit(&app_in_job) {
            tracing::error!(%error, "the page got no news of the added folder");
        }
        Ok(())
    })
}

/// Not the folder of Windows, not the drive it is on, and not the data of the program.
fn is_allowed(folder: &Path, env: &Environment, data: &Path) -> bool {
    let windows = env.known_folder(KnownFolder::WinDir);
    let system = windows
        .is_some_and(|windows| starts_with_ci(folder, windows) || starts_with_ci(windows, folder));
    !system && !starts_with_ci(folder, data)
}

/// The programs and launchers that a scan looks up as well.
fn add_programs(env: &mut Environment) {
    let scanner = RealFs::new(env);
    for issue in sk_games::enrich(env, &scanner) {
        tracing::warn!(key = %issue.message_key, args = ?issue.message_args, "added folder");
    }
    sk_system::enrich(env);
}

/// The reason for the user. The text of the error goes only to the log.
fn failure(error: EngineError) -> JobError {
    if let EngineError::Cancelled = error {
        return JobError::Cancelled;
    }
    tracing::warn!(%error, "the folder is not added");
    JobError::Failed(match error {
        EngineError::Collector(CollectorError::Io(_)) => CmdError::new("folder_unreadable"),
        _ => CmdError::new("scan_internal"),
    })
}

fn crashed(error: impl std::fmt::Display) -> JobError {
    tracing::error!(%error, "the search for programs crashed");
    JobError::Failed(CmdError::new("scan_internal"))
}

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;
