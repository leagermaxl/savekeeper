//! Opening a backup to restore it (SPEC-13 §4.7). A password takes about a second, a slow drive
//! longer.

use std::path::PathBuf;

use sk_backup::Passphrase;
use sk_engine::RestoreJob;
use sk_restore::BackupSource;
use tauri::{AppHandle, Manager, Runtime};
use tauri_specta::Event;

use super::{JobError, JobId, JobKind, JobSpec};
use crate::error::CmdError;
use crate::events::RestoreOpened;
use crate::restore::dto::OpenedBackupDto;
use crate::restore::errors::not_opened;
use crate::state::AppState;

/// Opens the backup at `path`, or answers `busy`. The one that is open is closed first. An error
/// comes with `sk://job-finished`, one with the password too.
///
/// A job that is stopped ends at once, although the reading may go on for a moment.
pub fn start<R: Runtime>(
    app: &AppHandle<R>,
    path: PathBuf,
    passphrase: Option<Passphrase>,
) -> Result<JobId, CmdError> {
    let spec = JobSpec {
        kind: JobKind::RestoreOpen,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let app_in_job = app.clone();
    super::start(app, spec, move |job| async move {
        let restore = &app_in_job.state::<AppState>().inner().restore;
        let opening = restore.opening(job.id, path.display().to_string());
        let source = BackupSource { path, passphrase };
        // Not cancelled in the middle, but nobody waits for it.
        let opened = tokio::select! {
            biased;
            () = job.cancel.cancelled() => Err(JobError::Cancelled),
            opened = RestoreJob::open(source) => opened.map_err(|error| {
                tracing::warn!(%error, "the backup was not opened");
                JobError::Failed(not_opened(&error))
            }),
        };
        let backup = opened?;
        let dto = OpenedBackupDto::from(&*backup);
        if !restore.opened(job.id, backup, dto.clone()) {
            return Err(JobError::Cancelled);
        }
        drop(opening);
        let event = RestoreOpened {
            job: job.id,
            backup: dto,
        };
        if let Err(error) = event.emit(&app_in_job) {
            tracing::error!(%error, "the page got no news of the open backup");
        }
        Ok(())
    })
}
