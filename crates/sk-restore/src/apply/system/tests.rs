//! winget, `netsh` and `pnputil` are never started here: all of them are fakes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sk_core::env::Environment;
use sk_core::events::InstallStage;
use sk_core::win::elevation::MockBroker;
use sk_core::CancellationToken;
use sk_system::{CmdOutput, ExportError, PackageId, WifiNetworks, WingetError};

use super::super::journal::{JournalAction, JournalStatus, RESTORES};
use super::super::report::{RestoreErrorCode as Code, RestoreReport, RestoreStatus, StepStatus};
use super::super::tests::{data_dir, log, options, Runner};
use super::super::ApplySteps;
use super::access::{Installer, OnStage, SystemAccess};
use super::results::{ProgramOutcome, WifiOutcome};
use crate::plan::tests::{id, Pc, ID, OTHER};
use crate::plan::ConflictStrategy;
use crate::RestorePlan;

mod drivers;
mod order;
mod programs;
mod unsaved;
mod wifi;

const PROGRAMS: &str = "a0";
const WIFI: &str = "a1";
const DRIVERS: &str = "a2";

/// How a tool ends.
type End = fn() -> Result<i32, ExportError>;

/// winget and `netsh`.
#[derive(Default)]
struct FakeSystem {
    no_winget: Option<WingetError>,
    /// Lowercase identifiers; `None`: winget does not tell.
    installed: Mutex<Option<BTreeSet<String>>>,
    /// Packages that are installed although winget reports a failure.
    late: &'static [&'static str],
    no_adapter: bool,
    /// The folder `restores`: the temporary folder of the restore cannot be created there.
    no_work: Option<PathBuf>,
    networks: WifiNetworks,
    no_service: Option<fn() -> ExportError>,
    /// By the package or network; without one it works.
    ends: BTreeMap<&'static str, End>,
    cancel: CancellationToken,
    /// The package or network during which the user stops the restore.
    cancel_at: Option<&'static str>,
    calls: Mutex<Vec<String>>,
    /// Every file that a tool got, with its content.
    files: Mutex<Vec<(PathBuf, String)>>,
}

impl FakeSystem {
    fn installed(packages: &[&str]) -> Self {
        let packages = packages.iter().map(|id| (*id).to_owned()).collect();
        Self {
            installed: Mutex::new(Some(packages)),
            ..Self::default()
        }
    }

    fn ends(mut self, ends: &[(&'static str, End)]) -> Self {
        self.ends = ends.iter().copied().collect();
        self
    }

    fn call(&self, tool: &str, name: &str, file: &Path) -> Result<i32, ExportError> {
        self.calls.lock().unwrap().push(format!("{tool} {name}"));
        let content = fs::read_to_string(file).unwrap();
        // Nobody else can change what the tool reads.
        #[cfg(windows)]
        {
            assert!(fs::write(file, "evil").is_err());
            assert!(fs::remove_file(file).is_err());
        }
        let mut files = self.files.lock().unwrap();
        files.push((file.to_path_buf(), content));
        if self.cancel_at == Some(name) {
            self.cancel.cancel();
            return Err(ExportError::Cancelled);
        }
        self.ends.get(name).map_or(Ok(0), |end| end())
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn contents(&self) -> Vec<String> {
        let files = self.files.lock().unwrap();
        files.iter().map(|(_, content)| content.clone()).collect()
    }
}

/// winget of a [`FakeSystem`].
struct FakeWinget(&'static FakeSystem);

impl SystemAccess for &'static FakeSystem {
    fn winget(&self, _: &Environment) -> Result<Box<dyn Installer>, WingetError> {
        match self.no_winget {
            Some(e) => Err(e),
            None => Ok(Box::new(FakeWinget(self))),
        }
    }

    fn has_wifi_adapter(&self) -> Option<bool> {
        for entry in self
            .no_work
            .iter()
            .flat_map(|dir| fs::read_dir(dir).unwrap())
        {
            let journal = entry.unwrap().path();
            if journal.extension().is_some_and(|e| e == "jsonl") {
                fs::write(journal.with_extension(""), "").unwrap();
            }
        }
        Some(!self.no_adapter)
    }

    fn wifi_networks(
        &self,
        _: &Environment,
        folder: &Path,
        _: &CancellationToken,
    ) -> Result<WifiNetworks, ExportError> {
        assert_eq!(fs::read_dir(folder).unwrap().count(), 0);
        fs::write(folder.join("Wi-Fi-Home.xml"), "").unwrap();
        match self.no_service {
            Some(e) => Err(e()),
            None => Ok(self.networks.clone()),
        }
    }

    fn add_wifi(
        &self,
        _: &Environment,
        file: &Path,
        _: &CancellationToken,
    ) -> Result<i32, ExportError> {
        let content = fs::read(file).unwrap();
        let name = sk_system::wifi_profile_name(&content).unwrap();
        self.call("netsh", &name, file)
    }
}

impl Installer for FakeWinget {
    fn installed(
        &self,
        list: &Path,
        _: &CancellationToken,
    ) -> Result<BTreeSet<String>, ExportError> {
        assert!(list.parent().unwrap().is_dir() && !list.exists());
        self.0.calls.lock().unwrap().push("list".to_owned());
        let installed = self.0.installed.lock().unwrap();
        installed.clone().ok_or(ExportError::Timeout)
    }

    fn install(
        &self,
        package: &PackageId,
        file: &Path,
        on_stage: OnStage<'_>,
        _: &CancellationToken,
    ) -> Result<CmdOutput, ExportError> {
        on_stage(InstallStage::Found);
        let id = package.as_str();
        let code = self.0.call("winget", id, file)?;
        if code == 0 || self.0.late.contains(&id) {
            if let Some(installed) = &mut *self.0.installed.lock().unwrap() {
                installed.insert(id.to_lowercase());
            }
        }
        Ok(CmdOutput {
            code,
            stdout: format!("Found {id}\r\n   - \r\nНе удалось установить пакет\r\n"),
            stderr: String::new(),
            truncated: false,
        })
    }
}

/// The access has to live as long as the installers that it gives away.
fn leak(system: FakeSystem) -> &'static FakeSystem {
    Box::leak(Box::new(system))
}

fn only(step: &str) -> ApplySteps {
    ApplySteps {
        programs: step == PROGRAMS,
        files: false,
        registry: false,
        wifi: step == WIFI,
        drivers: step == DRIVERS,
    }
}

/// Restores with a journal that takes only this number of lines.
fn run_with_lines(
    pc: &Pc,
    system: &&'static FakeSystem,
    lines: usize,
    steps: ApplySteps,
) -> RestoreReport {
    let mut runner = Runner::new(pc);
    runner.system = system;
    runner.journal_lines = lines;
    runner.run_steps(&pc.open(), &plan_of(pc), steps)
}

fn plan_of(pc: &Pc) -> RestorePlan {
    let backup = pc.open();
    let opts = options(ConflictStrategy::Skip);
    pc.try_plan(&backup, &opts).unwrap()
}

fn run(
    pc: &Pc,
    system: &&'static FakeSystem,
    elevation: MockBroker,
    plan: &RestorePlan,
    steps: ApplySteps,
) -> RestoreReport {
    let mut runner = Runner::new(pc);
    runner.system = system;
    runner.elevation = elevation;
    runner.cancel = system.cancel.clone();
    let report = runner.run_steps(&pc.open(), plan, steps);
    // Nothing of what the tools got is left, and all of it was in the data folder.
    let folder = data_dir(pc).join(RESTORES);
    for (file, _) in system.files.lock().unwrap().iter() {
        let work = file.parent().unwrap();
        assert!(work.ends_with("work") && !work.exists(), "{file:?}");
    }
    let left: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.metadata().unwrap().is_dir())
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(log(pc, &report).report, report);
    report
}

/// Action, target and status of all records.
fn records(pc: &Pc, report: &RestoreReport) -> Vec<(JournalAction, String, JournalStatus)> {
    let records = log(pc, report).records.into_iter();
    records
        .map(|r| (r.action, r.target.to_string_lossy().into_owned(), r.status))
        .collect()
}

fn codes(report: &RestoreReport) -> Vec<Code> {
    report.errors.iter().map(|issue| issue.code).collect()
}

/// Reasons of `finding`; none of them counts files.
fn reasons(report: &RestoreReport, finding: &str) -> Vec<Code> {
    let all = report.not_restored.iter();
    all.filter(|n| n.finding_id == id(finding) && n.files == 0)
        .map(|n| n.code)
        .collect()
}
