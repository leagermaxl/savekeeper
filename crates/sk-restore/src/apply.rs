//! Carries out a plan (SPEC-13 §4.3). This is the only code that writes to the folders of the
//! user, and what it writes comes from an untrusted backup.
//!
//! - A content gets into a temporary file first and is compared with its hash there.
//! - A replaced file is moved away and never deleted. Before that the journal says where to,
//!   so at any moment, also after a power loss, the file is at one of two known places.
//! - A new file replaces nothing, so it is not forced to the disk: after a power loss it may be
//!   damaged or missing in the journal. The report has the status `running` then.
//! - Nothing that exists is ever overwritten: all files are moved with
//!   [`rename_new`](sk_core::fs::rename_new).

mod files;
mod journal;
mod left_out;
mod look;
mod moves;
mod old_files;
mod outcome;
mod registry;
mod report;
mod retry;
mod rollback;
mod temp;
mod write;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use sk_backup::RetryPolicy;
use sk_core::env::{Environment, KnownFolder};
use sk_core::events::EventSink;
use sk_core::path::to_extended;
use sk_core::win::elevation::ElevationBroker;
use sk_core::CancellationToken;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::plan::folders::VolumeOf;
use crate::{OpenedBackup, RestoreError, RestorePlan};
use files::{FilePhase, Stop};
use journal::{Journal, Lines, RESTORES};
use old_files::{CreateDir, OldFiles};
use registry::access::{RegAccess, RegExe};
use registry::files::RegFiles;
use registry::RegistryPhase;

pub(crate) use old_files::is_in_old_files;

pub use journal::{JournalAction, JournalRecord, JournalStatus, RestoreLog};
pub use registry::rollback::{rollback_registry, RegistryRollbackReport};
pub use report::{
    FileCounts, NotRestored, RegistryCounts, RestoreErrorCode, RestoreIssue, RestoreReport,
    RestoreStatus, SkippedLink, StepResults, StepStatus,
};
pub use rollback::{rollback_files, RollbackReport, RollbackStatus, RollbackSummary};

/// What to restore (FR-13-13).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ApplySteps {
    /// Install programs with winget.
    pub programs: bool,
    /// Files.
    pub files: bool,
    /// Registry keys.
    pub registry: bool,
    /// Wi-Fi profiles.
    pub wifi: bool,
    /// Drivers.
    pub drivers: bool,
}

/// What a restore and its rollback work with.
#[derive(Clone)]
pub struct RestoreContext<'a> {
    /// The environment of the plan. `running_processes` are as they are now: files of a
    /// running program are not written (FR-13-14).
    pub env: &'a Environment,
    /// The `savekeeper-data` folder, for the journal and the report.
    pub data_dir: &'a Path,
    /// Drivers (SPEC-14 §4.5); a rollback does not need it.
    pub elevation: &'a dyn ElevationBroker,
    /// Retries for a file that another program holds (SPEC-10 FR-10-05).
    pub retry_locked: RetryPolicy,
    /// Progress.
    pub events: EventSink,
    /// Stops it; what is done stays.
    pub cancel: CancellationToken,
}

/// What tests replace.
struct Tools<'a> {
    volume_of: VolumeOf<'a>,
    /// Moves a file on its volume, but never replaces one.
    rename: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
    create_journal: &'a dyn Fn(&Path) -> io::Result<Box<dyn Lines>>,
    /// Creates a folder for old files.
    create_dir: CreateDir<'a>,
    /// Adds a part of the content to a temporary file.
    write: &'a dyn Fn(&mut File, &[u8]) -> io::Result<()>,
    sync: SyncFile<'a>,
    registry: &'a dyn RegAccess,
}

/// Waits until a file is on the disk.
type SyncFile<'a> = &'a dyn Fn(&File) -> io::Result<()>;

/// Restores what `plan`, which was made for this `backup`, says.
///
/// What is on the disk is looked at again before every file, and the strategy of the finding
/// decides on what has changed since the plan. A file that cannot be restored does not stop
/// the others. A stop by the user, a removed backup and a journal that cannot be written end
/// the restore: they are in [`RestoreReport::status`], because the report is needed to undo
/// what is done. An error means that nothing was changed.
///
/// Files are restored first, then registry keys. After a stop the next step is not run. Other
/// requested steps are not made yet: they are [`StepStatus::NotRun`].
///
/// This blocks for long: call it on a thread for blocking work.
pub async fn apply(
    backup: &OpenedBackup,
    plan: &RestorePlan,
    steps: ApplySteps,
    ctx: &RestoreContext<'_>,
) -> Result<RestoreReport, RestoreError> {
    apply_with(backup, plan, steps, ctx, &TOOLS)
}

const TOOLS: Tools<'static> = Tools {
    volume_of: &sk_core::fs::volume_info,
    rename: &sk_core::fs::rename_new,
    create_journal: &journal::create_file,
    create_dir: &create_dir,
    write: &|file, bytes| file.write_all(bytes),
    sync: &File::sync_all,
    registry: &RegExe,
};

fn create_dir(path: &Path) -> io::Result<()> {
    fs::create_dir(to_extended(path))
}

fn apply_with(
    backup: &OpenedBackup,
    plan: &RestorePlan,
    steps: ApplySteps,
    ctx: &RestoreContext<'_>,
    tools: &Tools<'_>,
) -> Result<RestoreReport, RestoreError> {
    let id = Uuid::new_v4();
    let requested = |step: bool| match step {
        true => StepStatus::NotRun,
        false => StepStatus::Skipped,
    };
    let started_at = OffsetDateTime::now_utc();
    let mut report = RestoreReport {
        restore_id: id,
        backup_id: backup.manifest.backup_id,
        owner: ctx.env.owner_tag(),
        owner_names: report::names_tag(ctx.env),
        status: RestoreStatus::Running,
        started_at,
        finished_at: None,
        steps: StepResults {
            programs: requested(steps.programs),
            files: requested(steps.files),
            registry: requested(steps.registry),
            wifi: requested(steps.wifi),
            drivers: requested(steps.drivers),
        },
        files: FileCounts::default(),
        registry: RegistryCounts::default(),
        journal_path: format!("{RESTORES}/{id}.jsonl"),
        restore_backup_dirs: Vec::new(),
        not_restored: Vec::new(),
        errors: Vec::new(),
        links: Vec::new(),
        interrupted_by: None,
        rollback: None,
        registry_rollback: None,
        registry_kept_changed: Vec::new(),
    };

    let dir = ctx.data_dir.join(RESTORES);
    fs::create_dir_all(to_extended(&dir)).map_err(|e| journal_error(&dir, e))?;
    let journal_path = dir.join(format!("{id}.jsonl"));
    let mut journal = (tools.create_journal)(&journal_path)
        .map(Journal::new)
        .map_err(|e| journal_error(&journal_path, e))?;
    let report_path = dir.join(format!("{id}.json"));
    // Without an end: this is what a crash leaves.
    write_report(&report_path, &report, tools.sync).map_err(|e| journal_error(&report_path, e))?;

    let mut stop = None;
    if steps.files {
        let home = ctx.env.known_folder(KnownFolder::Home);
        let old_files = OldFiles::new(tools.volume_of, tools.create_dir, home, stamp(started_at));
        let mut phase = FilePhase::new(backup, plan, ctx, tools, journal, old_files, id);
        let result = phase.run();
        report.steps.files = step_status(&result);
        journal = phase.finish(&mut report);
        stop = result.err();
    }
    if steps.registry {
        let mut phase = RegistryPhase {
            backup,
            ctx,
            access: tools.registry,
            sync: tools.sync,
            files: RegFiles::new(ctx.data_dir, id),
            journal,
            counts: RegistryCounts::default(),
            not_restored: Vec::new(),
            errors: Vec::new(),
        };
        let result = phase.run(plan, stop.as_ref());
        phase.finish(&mut report);
        if stop.is_none() {
            report.steps.registry = step_status(&result);
            stop = result.err();
        }
    }
    report.status = match stop {
        None => RestoreStatus::Finished,
        Some(Stop::Cancelled) => RestoreStatus::Cancelled,
        Some(Stop::Backup(_) | Stop::Journal(_)) => RestoreStatus::Interrupted,
    };
    report.interrupted_by = stop.and_then(|stop| stop.issue(ctx.env));
    report.finished_at = Some(OffsetDateTime::now_utc());
    if let Err(e) = write_report(&report_path, &report, tools.sync) {
        // The files are restored, and the journal has them.
        report.status = RestoreStatus::Interrupted;
        let issue = report.interrupted_by.take();
        report.interrupted_by = issue.or_else(|| Stop::Journal(e).issue(ctx.env));
    }
    Ok(report)
}

fn step_status(result: &Result<(), Stop>) -> StepStatus {
    match result {
        Ok(()) => StepStatus::Done,
        Err(Stop::Cancelled) => StepStatus::Cancelled,
        Err(_) => StepStatus::Failed,
    }
}

/// Replaces the report as a whole, so that a crash or a power loss leaves the old or the new
/// one: the journal is of no use without it.
fn write_report(path: &Path, report: &RestoreReport, sync: SyncFile<'_>) -> io::Result<()> {
    let temp = path.with_extension("json.tmp");
    let mut file = File::create(to_extended(&temp))?;
    file.write_all(&serde_json::to_vec_pretty(report)?)?;
    sync(&file)?;
    drop(file);
    fs::rename(to_extended(&temp), to_extended(path))
}

fn journal_error(path: &Path, source: io::Error) -> RestoreError {
    RestoreError::Journal {
        path: path.to_path_buf(),
        source,
    }
}

/// `20261015-101005`, local time.
fn stamp(started_at: OffsetDateTime) -> String {
    let offset = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
    let (year, month, day) = started_at.to_offset(offset).to_calendar_date();
    let (hour, minute, second) = started_at.to_offset(offset).to_hms();
    let month = u8::from(month);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

#[cfg(test)]
mod tests;
