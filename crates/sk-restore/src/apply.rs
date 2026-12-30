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
mod run;
mod stop;
mod system;
mod temp;
mod write;

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use sk_backup::RetryPolicy;
use sk_core::env::Environment;
use sk_core::events::EventSink;
use sk_core::path::to_extended;
use sk_core::win::elevation::ElevationBroker;
use sk_core::CancellationToken;

use crate::plan::folders::VolumeOf;
use crate::{OpenedBackup, RestoreError, RestorePlan};
use journal::Lines;
use old_files::CreateDir;
use registry::access::{RegAccess, RegExe};
use run::Run;
use system::access::{SystemAccess, SystemTools};

pub(crate) use old_files::is_in_old_files;

pub use journal::{JournalAction, JournalRecord, JournalStatus, RestoreLog};
pub use old_files::old_files_folder;
pub use registry::rollback::{rollback_registry, RegistryRollbackReport};
pub use report::{
    FileCounts, NotRestored, RegistryCounts, RestoreErrorCode, RestoreIssue, RestoreReport,
    RestoreStatus, SkippedLink, StepResults, StepStatus,
};
pub use rollback::{rollback_files, RollbackReport, RollbackStatus, RollbackSummary};
pub use system::results::{DriversResult, ProgramOutcome, ProgramResult, WifiOutcome, WifiResult};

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
    /// winget and `netsh`.
    system: &'a dyn SystemAccess,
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
/// The steps go in this order: programs, files, registry keys, Wi-Fi networks, drivers
/// (FR-13-13). After a stop the next steps are not run. A file has its place by the `plan`: to
/// restore what had none because its program was missing, install the programs alone, then make
/// a new plan (FR-13-18). Of programs and networks, the `selected` ones are restored.
///
/// This blocks for long: call it on a thread for blocking work. Only the drivers need a Tokio
/// runtime, with I/O and time (SPEC-14 §4.5).
pub async fn apply(
    backup: &OpenedBackup,
    plan: &RestorePlan,
    steps: ApplySteps,
    ctx: &RestoreContext<'_>,
) -> Result<RestoreReport, RestoreError> {
    // The future can move between threads, so it must not hold the tools while it waits.
    let mut run = Run::start(backup, plan, steps, ctx, &TOOLS)?;
    if let Some(task) = run.before_elevation(&TOOLS) {
        let (events, cancel) = (ctx.events.clone(), ctx.cancel.clone());
        let result = ctx.elevation.run(task, events, cancel).await;
        run.after_elevation(result, &TOOLS);
    }
    Ok(run.finish(&TOOLS))
}

const TOOLS: Tools<'static> = Tools {
    volume_of: &sk_core::fs::volume_info,
    rename: &sk_core::fs::rename_new,
    create_journal: &journal::create_file,
    create_dir: &create_dir,
    write: &|file, bytes| file.write_all(bytes),
    sync: &File::sync_all,
    registry: &RegExe,
    system: &SystemTools,
};

fn create_dir(path: &Path) -> io::Result<()> {
    fs::create_dir(to_extended(path))
}

#[cfg(test)]
mod tests;
