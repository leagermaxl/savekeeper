#![allow(clippy::unwrap_used)]

use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;
use sk_core::env::KnownFolder;
use sk_core::events::{Event, RestorePhase};
use sk_core::model::FindingId;
use sk_core::path::to_extended;
use sk_core::win::elevation::MockBroker;
use sk_system::{ExportError, WifiNetworks, WingetError};
use time::{Duration, OffsetDateTime};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::journal::{create_file, Lines, RESTORES};
use super::old_files::OLD_FILES;
use super::system::access::Installer;
use super::*;
use crate::plan::tests::{id, link_folder, snapshot, Pc, ID, OTHER, SAVED};
use crate::plan::{ConflictStrategy as S, PlanOptions, PlanWarning};
use crate::reg_file::RegFile;
use RestoreErrorCode as Code;

mod changes;
mod crash;
mod entries;
mod places;
mod stops;
#[cfg(windows)]
mod windows;

/// Restores a [`Pc`], with hooks.
pub(super) struct Runner<'a> {
    pc: &'a Pc,
    pub cancel: CancellationToken,
    /// Called before every move; an error is its result.
    pub before_move: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
    /// Number of lines the journal takes.
    pub journal_lines: usize,
    /// The program ends when they are used up; `true` if the last one is written before.
    pub journal_crash: Option<bool>,
    /// Called before a part of a content is written, and before a folder for old files is
    /// created; an error is its result.
    pub before_write: &'a dyn Fn() -> io::Result<()>,
    before_dir: &'a dyn Fn(&Path) -> io::Result<()>,
    pub registry: &'a dyn RegAccess,
    pub system: &'a dyn SystemAccess,
    pub elevation: MockBroker,
    /// Instead of `elevation`.
    pub broker: Option<&'a dyn ElevationBroker>,
    events: RefCell<Option<UnboundedReceiver<Event>>>,
}

/// Tests of the files have nothing to do with the registry of this computer.
struct NoRegistry;

impl RegAccess for NoRegistry {
    fn read(&self, _: &RegFile) -> io::Result<RegFile> {
        unreachable!("no registry")
    }
    fn import(&self, _: &Path, _: &CancellationToken) -> Result<(), ExportError> {
        unreachable!("no registry")
    }
}

/// Nor with winget and `netsh`.
pub(super) struct NoSystem;

impl SystemAccess for NoSystem {
    fn winget(&self, _: &Environment) -> Result<Box<dyn Installer>, WingetError> {
        unreachable!("no winget")
    }
    fn has_wifi_adapter(&self) -> Option<bool> {
        unreachable!("no Wi-Fi")
    }
    fn wifi_networks(
        &self,
        _: &Environment,
        _: &Path,
        _: &CancellationToken,
    ) -> Result<WifiNetworks, ExportError> {
        unreachable!("no netsh")
    }
    fn add_wifi(
        &self,
        _: &Environment,
        _: &Path,
        _: &CancellationToken,
    ) -> Result<i32, ExportError> {
        unreachable!("no netsh")
    }
}

/// A journal on a disk that gets full.
struct LimitedLines {
    file: Box<dyn Lines>,
    left: usize,
    crash: Option<bool>,
}

impl Lines for LimitedLines {
    fn write(&mut self, line: &[u8]) -> io::Result<()> {
        if let (0, Some(is_written)) = (self.left, self.crash) {
            if is_written {
                self.file.write(line)?;
            }
            panic!("crash");
        }
        self.left = self.left.checked_sub(1).ok_or(io::ErrorKind::StorageFull)?;
        self.file.write(line)
    }

    fn sync(&self) -> io::Result<()> {
        // Slow on a busy disk, and no test takes the power away.
        Ok(())
    }
}

impl<'a> Runner<'a> {
    pub fn new(pc: &'a Pc) -> Self {
        Self {
            pc,
            cancel: CancellationToken::new(),
            before_move: &|_, _| Ok(()),
            journal_lines: usize::MAX,
            journal_crash: None,
            before_write: &|| Ok(()),
            before_dir: &|_| Ok(()),
            registry: &NoRegistry,
            system: &NoSystem,
            elevation: MockBroker::new(),
            broker: None,
            events: RefCell::default(),
        }
    }

    fn data_dir(&self) -> PathBuf {
        data_dir(self.pc)
    }

    /// The events of the last restore.
    pub fn events(&self) -> Vec<Event> {
        let mut receiver = self.events.borrow_mut().take().unwrap();
        std::iter::from_fn(|| receiver.try_recv().ok()).collect()
    }

    pub fn run(&self, backup: &OpenedBackup, plan: &RestorePlan) -> RestoreReport {
        let steps = ApplySteps {
            files: true,
            ..Default::default()
        };
        self.run_steps(backup, plan, steps)
    }

    pub fn run_steps(
        &self,
        backup: &OpenedBackup,
        plan: &RestorePlan,
        steps: ApplySteps,
    ) -> RestoreReport {
        let (events, receiver) = unbounded_channel();
        *self.events.borrow_mut() = Some(receiver);
        let data_dir = self.data_dir();
        let ctx = RestoreContext {
            env: &self.pc.env,
            data_dir: &data_dir,
            elevation: self.broker.unwrap_or(&self.elevation),
            retry_locked: RetryPolicy {
                attempts: 2,
                delays_ms: vec![1],
            },
            events,
            cancel: self.cancel.clone(),
        };
        let tools = Tools {
            volume_of: &|path| Ok(self.pc.volume(path)),
            rename: &|from, to| {
                (self.before_move)(from, to)?;
                sk_core::fs::rename_new(from, to)
            },
            create_journal: &|path| {
                Ok(Box::new(LimitedLines {
                    file: create_file(path)?,
                    left: self.journal_lines,
                    crash: self.journal_crash,
                }))
            },
            create_dir: &|path| {
                (self.before_dir)(path)?;
                create_dir(path)
            },
            write: &|file, bytes| {
                (self.before_write)()?;
                file.write_all(bytes)
            },
            sync: &|_| Ok(()),
            registry: self.registry,
            system: self.system,
        };
        let mut run = Run::start(backup, plan, steps, &ctx, &tools).unwrap();
        if let Some(task) = run.before_elevation(&tools) {
            let result = ctx
                .elevation
                .run(task, ctx.events.clone(), ctx.cancel.clone());
            let result = sk_system::block_on(async { Ok(result.await) }).unwrap();
            run.after_elevation(result, &tools);
        }
        run.finish(&tools)
    }
}

pub(super) fn data_dir(pc: &Pc) -> PathBuf {
    pc.dir.path().join("data")
}

pub(super) fn options(strategy: S) -> PlanOptions {
    PlanOptions {
        default_strategy: strategy,
        ..Default::default()
    }
}

/// Plans and restores.
pub(super) fn restore(pc: &Pc, strategy: S) -> RestoreReport {
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(strategy)).unwrap();
    let report = Runner::new(pc).run(&backup, &plan);
    check_no_temp_files(pc);
    report
}

pub(super) fn check_no_temp_files(pc: &Pc) {
    for (path, ..) in snapshot(pc.dir.path()) {
        assert!(!path.to_string_lossy().contains(".sk-tmp"), "{path:?}");
    }
}

pub(super) fn log(pc: &Pc, report: &RestoreReport) -> RestoreLog {
    RestoreLog::read(&data_dir(pc), report.restore_id).unwrap()
}

/// The only restore of a program that has crashed.
pub(super) fn log_after_crash(pc: &Pc) -> RestoreLog {
    let mut found = fs::read_dir(data_dir(pc).join(RESTORES)).unwrap();
    let path = found.next().unwrap().unwrap().path();
    let id = path.file_stem().unwrap().to_string_lossy().parse().unwrap();
    RestoreLog::read(&data_dir(pc), id).unwrap()
}

pub(super) fn read(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    fs::read_to_string(to_extended(path)).unwrap_or_else(|e| panic!("{path:?}: {e}"))
}

/// `created, overwritten, renamed, skipped, identical, failed`.
pub(super) fn counts(report: &RestoreReport) -> [u64; 6] {
    let files = &report.files;
    [
        files.created,
        files.overwritten,
        files.renamed,
        files.skipped,
        files.identical,
        files.failed,
    ]
}

/// Finding, code and number of files of everything that is not restored.
pub(super) fn not_restored(report: &RestoreReport) -> Vec<(FindingId, Code, u64)> {
    let all = report.not_restored.iter();
    let all: Vec<_> = all
        .map(|n| (n.finding_id.clone(), n.code, n.files))
        .collect();
    let files: u64 = all.iter().map(|(_, _, files)| files).sum();
    assert_eq!(files, report.files.failed + report.files.not_tried);
    all
}

pub(super) fn codes(report: &RestoreReport) -> Vec<Code> {
    report.errors.iter().map(|issue| issue.code).collect()
}

/// Whether the old content is where the user or the rollback finds it: at its place, or at the
/// path in a record that may be undone.
fn is_findable(pc: &Pc, name: &str, content: &str, log: &RestoreLog) -> bool {
    let has = |path: &Path| fs::read_to_string(to_extended(path)).is_ok_and(|c| c == content);
    let saved = log.records.iter().filter(|record| {
        record.status != JournalStatus::Failed && record.target.ends_with(Path::new(name))
    });
    has(&pc.at(name)) || saved.flat_map(|record| &record.backup_copy).any(|p| has(p))
}

#[test]
fn an_apply_can_move_between_threads() {
    fn check<T: Send>(_: impl Fn(&'static OpenedBackup, &'static RestoreContext<'static>) -> T) {}
    static PLAN: std::sync::OnceLock<RestorePlan> = std::sync::OnceLock::new();
    check(|backup, ctx| apply(backup, PLAN.get().unwrap(), ApplySteps::default(), ctx));
}

/// The real tools; without anything in the backup for a step nothing is started.
#[tokio::test]
async fn the_public_function_restores() {
    let mut pc = Pc::new();
    pc.save(ID, "a/b.txt", "saved");
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Skip)).unwrap();
    let (events, _receiver) = unbounded_channel();
    let ctx = RestoreContext {
        env: &pc.env,
        data_dir: &data_dir(&pc),
        elevation: &MockBroker::new(),
        retry_locked: RetryPolicy::default(),
        events,
        cancel: CancellationToken::new(),
    };
    let steps = ApplySteps {
        programs: true,
        files: true,
        registry: true,
        wifi: true,
        drivers: true,
    };
    let report = apply(&backup, &plan, steps, &ctx).await.unwrap();
    assert_eq!(read(pc.at("a/b.txt")), "saved");
    let expected = StepResults {
        programs: StepStatus::Done,
        files: StepStatus::Done,
        registry: StepStatus::Done,
        wifi: StepStatus::Done,
        drivers: StepStatus::Done,
    };
    assert_eq!(report.steps, expected);
    assert_eq!(report.status, RestoreStatus::Finished);
    assert_eq!(log(&pc, &report).report, report);
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["steps"]["wifi"], "done");
    assert_eq!(
        json["journal_path"],
        format!("restores/{}.jsonl", report.restore_id)
    );
}

#[test]
fn no_step_changes_nothing() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Skip)).unwrap();
    let report = Runner::new(&pc).run_steps(&backup, &plan, ApplySteps::default());
    assert_eq!(report.steps, StepResults::default());
    assert!(!pc.at("").exists());
    assert_eq!(log(&pc, &report).records, []);
}
