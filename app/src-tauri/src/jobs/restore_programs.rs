//! Installing the programs of the open backup with winget (SPEC-13 §4.5, §4.7). It is a restore
//! of the step `programs` alone; the user has agreed to the licenses.

use std::collections::BTreeSet;
use std::sync::Arc;

use sk_backup::ManifestTarget;
use sk_core::events::Event;
use sk_core::CancellationToken;
use sk_restore::{OpenedBackup, PlanOptions, RestoreError};
use tauri::{AppHandle, Manager, Runtime};
use tauri_specta::Event as _;
use tokio::sync::mpsc::unbounded_channel;

use super::{JobContext, JobError, JobId, JobKind, JobSpec};
use crate::error::CmdError;
use crate::events::RestoreProgramsFinished;
use crate::restore::errors::failed;
use crate::restore::planning;
use crate::restore::programs::{InstallOutcome, ProgramsInstalledDto};
use crate::restore::Installing;
use crate::state::AppState;

/// Installs the programs `ids` of the last plan, or answers `busy`, `restore_not_open`,
/// `plan_outdated` or `unknown_program`. Afterwards the plan is outdated, however it ends.
///
/// Its result is in [`Restore`](crate::restore::Restore) and has been sent to the page before
/// `sk://job-finished`.
pub fn start<R: Runtime>(app: &AppHandle<R>, ids: Vec<String>) -> Result<JobId, CmdError> {
    let state = app.state::<AppState>();
    state.jobs.refuse(JobKind::RestorePrograms)?;
    let planned = state.restore.current_plan()?;
    let wanted: BTreeSet<String> = ids.into_iter().collect();
    // In the order of the plan: that is the order of the installation.
    let packages = planned.selected.plan.programs.iter();
    let ids: Vec<String> = packages
        .flat_map(|programs| &programs.packages)
        .map(|program| program.package.as_str().to_owned())
        .filter(|id| wanted.contains(id))
        .collect();
    if ids.is_empty() || ids.len() != wanted.len() {
        return Err(CmdError::new("unknown_program"));
    }
    let backup = Arc::clone(planned.selected.backup());
    let spec = JobSpec {
        kind: JobKind::RestorePrograms,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let app_in_job = app.clone();
    super::start(app, spec, move |job| async move {
        let state = app_in_job.state::<AppState>();
        let Some(installing) = state.restore.begin_install(job.id, &backup, &ids) else {
            // The page has closed the backup meanwhile.
            return Err(JobError::Cancelled);
        };
        let result = install(&state, &backup, &ids, &job, &installing).await;
        installing.end(result.clone());
        let end = match (result.outcome, &result.error) {
            (InstallOutcome::Cancelled, _) => Err(JobError::Cancelled),
            (_, Some(error)) => Err(JobError::Failed(error.clone())),
            (_, None) => Ok(()),
        };
        let event = RestoreProgramsFinished {
            job: job.id,
            result,
        };
        if let Err(error) = event.emit(&app_in_job) {
            tracing::error!(%error, "the page got no news of the installed programs");
        }
        end
    })
}

async fn install(
    state: &AppState,
    backup: &Arc<OpenedBackup>,
    ids: &[String],
    job: &JobContext,
    installing: &Installing,
) -> ProgramsInstalledDto {
    let not_started = |error: RestoreError| {
        if let RestoreError::Cancelled = error {
            return ProgramsInstalledDto::not_started(ids, None);
        }
        tracing::warn!(%error, "no program was installed");
        ProgramsInstalledDto::not_started(ids, Some(failed(&error)))
    };
    let (restore, _) = match planning::job(state).await {
        Ok(restore) => restore,
        Err(error) => return ProgramsInstalledDto::not_started(ids, Some(error)),
    };
    // A plan of the programs alone: the big one stays as the page shows it.
    let options = options(backup, job.cancel.clone());
    let mut prepared = match restore.plan(Arc::clone(backup), options).await {
        Ok(prepared) => prepared,
        Err(error) => return not_started(error),
    };
    let programs = prepared.plan.programs.iter_mut();
    for program in programs.flat_map(|programs| &mut programs.packages) {
        program.selected = ids.iter().any(|id| id == program.package.as_str());
    }
    let (events, mut received) = unbounded_channel();
    let install = &state.restore_tools.install;
    let mut work = install(restore, Arc::new(prepared), events, job.cancel.clone());
    let relay = |event: Event| {
        if let Event::ProgramInstall { id, stage } = &event {
            installing.stage(id, *stage);
        }
        // Nobody listening is not an error.
        let _ = job.events.send(event);
    };
    let report = loop {
        tokio::select! {
            Some(event) = received.recv() => relay(event),
            report = &mut work => break report,
        }
    };
    while let Ok(event) = received.try_recv() {
        relay(event);
    }
    match report {
        Ok(report) => ProgramsInstalledDto::new(&report),
        Err(error) => not_started(error),
    }
}

/// Only the lists of programs.
fn options(backup: &OpenedBackup, cancel: CancellationToken) -> PlanOptions {
    let findings = backup.manifest.findings.iter();
    let programs = findings.filter(|finding| {
        matches!(&finding.target, ManifestTarget::SystemExport { exporter_id, .. }
            if exporter_id == "winget" || exporter_id == "programs")
    });
    PlanOptions {
        selection: Some(programs.map(|finding| finding.id.clone()).collect()),
        cancel,
        ..PlanOptions::default()
    }
}

#[cfg(test)]
#[path = "restore_programs_tests.rs"]
mod tests;
