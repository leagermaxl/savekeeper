//! The backup session (SPEC-10 §4.1, §4.3): `begin` writes everything selected into
//! `<name>.partial`, `retry_locked` tries the locked files again, `finalize` writes the
//! manifest, verifies the backup and gives it its final name, `abort` ends it without one.
//!
//! Nothing has the final name before everything is written, and no existing file gets
//! replaced (FR-10-07). The session removes only what it created itself ([`owned`]).
//!
//! The file phase and `finalize` do not yield: they copy on the thread that polls the
//! future. Run a backup on a thread of its own or a multi-thread runtime, so that the
//! cancellation can come from elsewhere.

mod backup_log;
mod context;
mod create;
mod encrypted;
mod end;
mod manifest_file;
#[cfg(test)]
mod message;
mod names;
mod owned;
mod report_files;
mod temp;
mod verified;

use std::fmt;
use std::io;
use std::path::Path;
use std::sync::Arc;

use sk_core::env::Environment;
use sk_core::events::Event;
use sk_core::win::power::KeepAwake;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::exports::ExportPhase;
use crate::files::{EntryLog, FilePhase, FilesError, FilesState, Progress};
use crate::registry::{BranchExporter, RegExe, RegistryPhase};
use crate::sink::ArchiveSink;
use crate::{BackupError, BackupRequest, BackupResult, ExportFile, LockedEntry, RetryOutcome};

use backup_log::Timeline;
pub use context::BackupContext;
use end::copy_of;
pub use names::default_backup_name;
pub(crate) use names::is_temp_name;
use names::Names;
#[cfg(all(test, windows))]
pub(crate) use owned::remove_readonly;
#[cfg(windows)]
pub(crate) use owned::with_pauses;
use owned::Owned;
pub(crate) use owned::{
    remove as remove_own, remove_contents, remove_empty, Kind as OwnKind, MARKERS,
};

// For the tests below, which take everything from here.
#[cfg(test)]
use crate::sink::SinkError;
#[cfg(test)]
use sk_core::{config::BackupFormat, model::Target};
#[cfg(test)]
use std::io::ErrorKind;

/// A backup between its phases: everything is written into the `.partial`, but the
/// manifest is not and the final name is not given yet.
///
/// While it exists, the computer does not go to sleep on its own.
///
/// End it with [`finalize`] or [`abort`]. Dropping it removes the `.partial`, unless
/// `keep_partial_on_cancel` is set; then it stays without a manifest.
pub struct BackupSession {
    // The first fields are dropped first: open files cannot be removed.
    /// The container; `None` once it is closed.
    sink: Option<Box<dyn ArchiveSink>>,
    /// `entries.jsonl`; `None` once it is closed.
    log: Option<EntryLog>,
    journal: Owned,
    partial: Owned,
    /// Temporary folder of the export and registry phases, until it is removed.
    temp: Option<Owned>,
    /// Index in `state.errors` of the error that `temp` could not be removed.
    temp_error: Option<usize>,
    names: Names,
    number: u32,
    request: BackupRequest,
    env: Arc<Environment>,
    app_version: String,
    backup_id: Uuid,
    created_at: OffsetDateTime,
    /// Free space the backup needs, for [`BackupError::DiskFull`].
    required_bytes: u64,
    progress: Progress,
    state: FilesState,
    /// `report.html`, `README.txt` and `logs/backup.log`, once they are in the container; not
    /// in the manifest.
    service_files: Vec<ExportFile>,
    /// For `logs/backup.log`.
    timeline: Timeline,
    /// All files are written: only a cancellation may remove the container now.
    completing: bool,
    /// The last phase was reported: it is too late to cancel.
    finishing: bool,
    /// A write failed in [`retry_locked`]: the container is not to be trusted any more.
    broken: Option<io::Error>,
    #[cfg(test)] // Called between the verification and the manifest.
    before_manifest: Option<Box<dyn FnOnce() + Send>>,
    #[cfg(test)] // Called after every step of the encryption.
    on_step: Option<encrypted::OnStep>,
    /// Keeps the computer awake (SPEC-02 §3.9), also while the user is asked. Dropped last,
    /// after the files above are removed.
    awake: Option<Box<dyn Send>>,
}

impl fmt::Debug for BackupSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackupSession")
            .field("backup_id", &self.backup_id)
            .field("partial", &self.partial.path())
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// What tests replace.
struct Tools<'a> {
    branches: &'a dyn BranchExporter,
    /// Gets the container once it is created.
    wrap: &'a (dyn Fn(Box<dyn ArchiveSink>) -> Box<dyn ArchiveSink> + Sync),
    /// Keeps the computer awake until the result is dropped.
    keep_awake: fn() -> io::Result<Box<dyn Send>>,
}

/// For [`Tools::keep_awake`]. Everybody can see the reason (`powercfg /requests`).
fn keep_awake() -> io::Result<Box<dyn Send>> {
    let request = KeepAwake::new("SaveKeeper is making a backup")?;
    Ok(Box::new(request))
}

/// Makes a whole backup: [`begin`] and [`finalize`], without a retry in between.
pub async fn run_backup(
    req: BackupRequest,
    ctx: &BackupContext,
) -> Result<BackupResult, BackupError> {
    let session = begin(req, ctx).await?;
    finalize(session, ctx).await
}

/// Checks the request ([`estimate`](crate::estimate())) and writes everything selected
/// into a new `.partial`: exports, registry, files.
///
/// Locked, missing and unreadable files do not stop it. On an error the `.partial` is
/// removed, or kept with a manifest with the status `incomplete` if
/// `keep_partial_on_cancel` is set and the target still takes it (FR-10-08, §5).
pub async fn begin(req: BackupRequest, ctx: &BackupContext) -> Result<BackupSession, BackupError> {
    let tools = Tools {
        branches: &RegExe,
        wrap: &|sink| sink,
        keep_awake,
    };
    begin_with(req, ctx, &tools).await
}

async fn begin_with(
    req: BackupRequest,
    ctx: &BackupContext,
    tools: &Tools<'_>,
) -> Result<BackupSession, BackupError> {
    let mut session = BackupSession::create(req, ctx, tools)?;
    match session.write_all(ctx, tools).await {
        Ok(()) => Ok(session),
        Err(stop) => {
            let keep = session.request.options.keep_partial_on_cancel;
            Err(session.stop(stop, keep))
        }
    }
}

/// Tries the locked files once more (FR-10-06), after the user has closed the programs
/// in [`BackupSession::locked`].
///
/// After an error the session is still there, with the files that were not saved among
/// the locked ones: end it with [`abort`]. After a failed write [`finalize`] refuses it.
pub async fn retry_locked(
    session: &mut BackupSession,
    ctx: &BackupContext,
) -> Result<RetryOutcome, BackupError> {
    let result = match &session.broken {
        Some(e) => Err(FilesError::Target(copy_of(e))),
        None => session
            .file_phase(ctx)
            .and_then(|mut phase| phase.retry_locked()),
    };
    match result {
        Ok(outcome) => {
            session.timeline.add(&format!(
                "locked files were tried again: {} saved, {} locked, {} failed",
                outcome.saved, outcome.locked, outcome.failed
            ));
            Ok(outcome)
        }
        Err(stop) => {
            if let FilesError::Target(e) = &stop {
                session.broken = Some(copy_of(e));
            }
            Err(session.error(stop, Some(session.partial.path().to_path_buf())))
        }
    }
}

/// Writes the manifest and gives the backup its final name: that of the target or, if
/// it is taken, with ` (2)`, ` (3)`, …
///
/// With `options.verify` everything is read back first (FR-10-09). If something differs,
/// the result has the status [`VerifyFailed`](crate::BackupStatus::VerifyFailed) and
/// `output_path` is the kept `.partial`: it gets no final name.
///
/// Errors are the same as those of [`begin`], and [`BackupError::EntryLog`],
/// [`BackupError::Unverified`] and [`BackupError::Rename`], after which the `.partial` is
/// always kept. Once all files are written, every error but a cancellation keeps it, with
/// the list of saved files. Once the manifest is written, it is too late to cancel:
/// `BackupPhase::Finish` is reported, and the backup ends as if nobody had tried.
///
/// With `options.encryption` the finished `zip` is then encrypted (`encrypted.rs`): it can be
/// cancelled until the final name is given, and after any other error, mostly
/// [`BackupError::NotEncrypted`], the complete plain `.partial` stays.
pub async fn finalize(
    session: BackupSession,
    ctx: &BackupContext,
) -> Result<BackupResult, BackupError> {
    session.finish(ctx)
}

/// Ends the backup without a result. With `keep_partial` the `.partial` stays, with a
/// manifest with the status `incomplete` if the target takes it; else it is removed.
pub fn abort(session: BackupSession, keep_partial: bool) -> Result<(), BackupError> {
    match session.stop(FilesError::Cancelled, keep_partial) {
        BackupError::Cleanup { paths, source, .. } => Err(BackupError::Cleanup {
            paths,
            source,
            cause: None,
        }),
        _ => Ok(()),
    }
}

impl BackupSession {
    /// The locked files with the processes that hold them.
    pub fn locked(&self) -> Vec<LockedEntry> {
        manifest_file::locked(&self.state)
    }

    /// The unfinished backup: a file for `zip`, a folder for `dir`.
    pub fn partial_path(&self) -> &Path {
        self.partial.path()
    }

    /// All phases of [`begin`].
    async fn write_all(
        &mut self,
        ctx: &BackupContext,
        tools: &Tools<'_>,
    ) -> Result<(), FilesError> {
        self.export_all(ctx, tools).await?;
        // Early: it may hold Wi-Fi keys. If that fails, `finish` tries again and reports it.
        let _ = self.remove_temp();
        for warning in self.clean_warnings() {
            // Nobody listening is not an error.
            let _ = ctx.events.send(Event::Issue {
                issue: warning.issue,
            });
        }
        self.log_phase("exports and registry");
        let report = Arc::clone(&self.request.report);
        let selection = self.request.selection.clone();
        self.file_phase(ctx)?.run(&report.findings, &selection)?;
        self.log_phase("files");
        Ok(())
    }

    /// The export and registry phases.
    async fn export_all(
        &mut self,
        ctx: &BackupContext,
        tools: &Tools<'_>,
    ) -> Result<(), FilesError> {
        let Self {
            sink: Some(sink),
            temp,
            request,
            progress,
            state,
            ..
        } = self
        else {
            return Err(closed());
        };
        // A path that does not exist: the phases record it for every finding.
        let missing = ctx.data_dir.join("no-temporary-folder");
        let temp_dir = temp.as_ref().map_or(missing.as_path(), Owned::path);
        let findings = &request.report.findings;
        ExportPhase {
            env: &ctx.env,
            exporters: &*ctx.exporters,
            elevation: &*ctx.elevation,
            temp_dir,
            retry: &request.options.retry_locked,
            events: &ctx.events,
            cancel: &ctx.cancel,
            sink: &mut **sink,
            progress,
            state,
        }
        .run(findings, &request.selection)
        .await?;
        RegistryPhase {
            registry: &*ctx.registry,
            branches: tools.branches,
            temp_dir,
            cancel: &ctx.cancel,
            sink: &mut **sink,
            progress,
            state,
        }
        .run(findings, &request.selection)
        .await
    }

    /// The file phase over the state of the session.
    fn file_phase<'a>(&'a mut self, ctx: &'a BackupContext) -> Result<FilePhase<'a>, FilesError> {
        let Self {
            sink: Some(sink),
            log: Some(log),
            request,
            progress,
            state,
            ..
        } = self
        else {
            return Err(closed());
        };
        Ok(FilePhase {
            env: &ctx.env,
            scanner: &*ctx.scanner,
            excludes: &ctx.excludes,
            excludes_names_only: &ctx.excludes_names_only,
            retry: &request.options.retry_locked,
            cancel: &ctx.cancel,
            sink: &mut **sink,
            log,
            progress,
            state,
        })
    }

    /// Removes the temporary folder; after a failure it is still in `temp`.
    fn remove_temp(&mut self) -> io::Result<()> {
        if let Some(temp) = &mut self.temp {
            temp.try_remove()?;
        }
        self.temp = None;
        // It was reported by an earlier attempt.
        if let Some(index) = self.temp_error.take() {
            self.state.errors.remove(index);
        }
        Ok(())
    }
}

/// The session was used after its end.
fn closed() -> FilesError {
    FilesError::Target(io::Error::other("the backup is closed"))
}

#[cfg(test)]
mod encrypt_tests;
#[cfg(test)]
mod failure_tests;
#[cfg(all(test, windows))]
mod live_tests;
#[cfg(all(test, windows))]
mod lost_tests;
#[cfg(test)]
mod phase_tests;
#[cfg(test)]
mod test_util;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod verify_tests;
#[cfg(all(test, windows))]
mod verify_win_tests;
#[cfg(test)]
mod verify_zip_tests;
#[cfg(all(test, windows))]
mod win_tests;
