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

mod context;
mod encrypted;
mod end;
mod manifest_file;
mod message;
mod names;
mod owned;
mod temp;
mod verified;

use std::fmt;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::sync::Arc;

use sk_core::config::BackupFormat;
use sk_core::env::Environment;
use sk_core::model::Target;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::encrypt::{is_long_enough, MIN_PASSPHRASE_CHARS};
use crate::estimate::required_space;
use crate::exports::ExportPhase;
use crate::files::{EntryLog, FilePhase, FilesError, FilesState, Progress};
use crate::registry::{BranchExporter, RegExe, RegistryPhase};
use crate::sink::{ArchiveSink, DirSink, SinkError, ZipSink};
use crate::{
    estimate, BackupError, BackupRequest, BackupResult, FsKind, LockedEntry, RetryOutcome,
};

pub use context::BackupContext;
pub use names::default_backup_name;
pub(crate) use names::is_temp_name;
use names::Names;
use owned::{Kind, Owned};

/// A backup between its phases: everything is written into the `.partial`, but the
/// manifest is not and the final name is not given yet.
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
    /// All files are written: only a cancellation may remove the container now.
    completing: bool,
    /// A write failed in [`retry_locked`]: the container is not to be trusted any more.
    broken: Option<io::Error>,
    #[cfg(test)] // Called between the verification and the manifest.
    before_manifest: Option<Box<dyn FnOnce() + Send>>,
    #[cfg(test)] // Called after every step of the encryption.
    on_step: Option<encrypted::OnStep>,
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
    result.map_err(|stop| {
        if let FilesError::Target(e) = &stop {
            session.broken = Some(copy_of(e));
        }
        session.error(stop, Some(session.partial.path().to_path_buf()))
    })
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
/// the list of saved files. Once the manifest is written, it is too late to cancel.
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

    /// Checks the request and creates the empty `.partial`.
    fn create(
        request: BackupRequest,
        ctx: &BackupContext,
        tools: &Tools<'_>,
    ) -> Result<Self, BackupError> {
        // Before anything is created (§4.7).
        if let Some(passphrase) = &request.options.encryption {
            if !is_long_enough(passphrase) {
                return Err(BackupError::PassphraseTooShort {
                    min_chars: MIN_PASSPHRASE_CHARS,
                });
            }
        }
        let estimate = estimate(&request)?;
        if !estimate.blockers.is_empty() {
            return Err(BackupError::Blocked {
                blockers: estimate.blockers,
            });
        }
        if ctx.cancel.is_cancelled() {
            return Err(BackupError::Cancelled { partial: None });
        }
        let names = Names::new(
            &request.target.parent_dir,
            &request.target.name,
            request.options.format,
            &ctx.env.machine_name,
        )
        .encrypted(request.options.encryption.is_some());
        let created_at = OffsetDateTime::now_utc();
        let target_error = |source| BackupError::Target {
            path: names.parent.clone(),
            source,
        };
        let files = create_files(&names, &request, ctx).map_err(target_error)?;
        let mut session = Self {
            sink: Some((tools.wrap)(files.sink)),
            log: Some(files.log),
            journal: files.journal,
            partial: files.partial,
            temp: None,
            temp_error: None,
            number: files.number,
            names,
            env: Arc::clone(&ctx.env),
            app_version: ctx.app_version.clone(),
            backup_id: Uuid::new_v4(),
            created_at,
            required_bytes: required_space(&estimate, &request.options),
            progress: Progress::new(
                ctx.events.clone(),
                estimate.total_bytes,
                estimate.file_count,
            ),
            state: FilesState::default(),
            completing: false,
            broken: None,
            #[cfg(test)]
            before_manifest: None,
            #[cfg(test)]
            on_step: None,
            request,
        };
        session.create_temp(ctx, estimate.fs_kind == FsKind::Network);
        Ok(session)
    }

    /// Creates the temporary folder if a finding needs it; without it those fail (P7).
    fn create_temp(&mut self, ctx: &BackupContext, remote: bool) {
        let needs_temp = |target: &Target| {
            matches!(
                target,
                Target::SystemExport { .. }
                    | Target::Registry {
                        recursive: true,
                        ..
                    }
            )
        };
        let (findings, selection) = (&self.request.report.findings, &self.request.selection);
        if !findings
            .iter()
            .any(|f| selection.contains(&f.id) && needs_temp(&f.target))
        {
            return;
        }
        let name = self.names.numbered(self.number);
        let created = temp::create(&self.names.parent, remote, &name, &ctx.data_dir);
        self.temp = created
            .ok()
            .map(|path| Owned::new(path, Kind::Folder, &ctx.env, &ctx.events).hold());
    }

    async fn write_all(
        &mut self,
        ctx: &BackupContext,
        tools: &Tools<'_>,
    ) -> Result<(), FilesError> {
        self.export_all(ctx, tools).await?;
        // Early: it may hold Wi-Fi keys. If that fails, `finish` tries again and reports it.
        let _ = self.remove_temp();
        let report = Arc::clone(&self.request.report);
        let selection = self.request.selection.clone();
        self.file_phase(ctx)?.run(&report.findings, &selection)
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

/// The empty `.partial` and the journal, open.
struct NewFiles {
    sink: Box<dyn ArchiveSink>,
    log: EntryLog,
    journal: Owned,
    partial: Owned,
    number: u32,
}

/// Creates them under the first free number; what an earlier run left stays (§5).
fn create_files(names: &Names, req: &BackupRequest, ctx: &BackupContext) -> io::Result<NewFiles> {
    let options = &req.options;
    let mut number = 0;
    loop {
        number += 1;
        if !names.are_free(number) {
            continue;
        }
        let path = names.partial(number);
        let created: Result<(Box<dyn ArchiveSink>, _), SinkError> = match options.format {
            BackupFormat::Zip => ZipSink::create(&path, options.compression_level)
                .map(|sink| (Box::new(sink) as _, Kind::File)),
            BackupFormat::Dir => {
                DirSink::create(&path).map(|sink| (Box::new(sink) as _, Kind::Folder))
            }
        };
        let (sink, kind) = match created {
            Ok(created) => created,
            // Taken since the check.
            Err(SinkError::Target(e)) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(SinkError::Target(e)) => return Err(e),
            Err(e) => return Err(io::Error::other(e)),
        };
        let mut partial = Owned::new(path, kind, &ctx.env, &ctx.events);
        let path = names.journal(number);
        let log = match EntryLog::create(&path) {
            Ok(log) => log,
            Err(e) => {
                drop(sink);
                partial.remove()?;
                if e.kind() == ErrorKind::AlreadyExists {
                    continue;
                }
                return Err(e);
            }
        };
        let mut journal = Owned::new(path, Kind::File, &ctx.env, &ctx.events);
        if options.format == BackupFormat::Dir {
            // Goes away with the folder it is in.
            journal.keep();
        }
        if options.keep_partial_on_cancel {
            journal.keep();
            partial.keep();
        }
        return Ok(NewFiles {
            sink,
            log,
            journal,
            partial,
            number,
        });
    }
}

/// The session was used after its end.
fn closed() -> FilesError {
    FilesError::Target(io::Error::other("the backup is closed"))
}

/// `io::Error` cannot be cloned; the OS code is what matters.
fn copy_of(e: &io::Error) -> io::Error {
    match e.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::new(e.kind(), e.to_string()),
    }
}

#[cfg(test)]
mod encrypt_tests;
#[cfg(test)]
mod failure_tests;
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
