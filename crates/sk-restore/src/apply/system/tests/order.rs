//! All steps together.

use std::io;

use sk_core::events::{Event, RestorePhase};

use super::*;
use crate::apply::registry::access::RegAccess;
use crate::apply::{rollback_files, RestoreContext, RollbackStatus};
use crate::reg_file::tests::{file, KEY};
use crate::reg_file::RegFile;

/// Registry that has everything already, and notes when it is read.
struct Same(&'static FakeSystem);

impl RegAccess for Same {
    fn read(&self, like: &RegFile) -> io::Result<RegFile> {
        self.0.calls.lock().unwrap().push("registry".to_owned());
        Ok(like.clone())
    }

    fn import(&self, _: &Path, _: &CancellationToken) -> Result<(), ExportError> {
        unreachable!("nothing to import")
    }
}

const ALL: ApplySteps = ApplySteps {
    programs: true,
    files: true,
    registry: true,
    wifi: true,
    drivers: true,
};

fn pc() -> Pc {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    fs::create_dir_all(pc.backup().join("registry")).unwrap();
    let reg = file("\"a\"=\"new\"");
    let path = format!("registry/{OTHER}.reg");
    fs::write(pc.backup().join(&path), &reg).unwrap();
    let finding = pc.finding(OTHER, "{DOCUMENTS}");
    finding["target"] = serde_json::json!({
        "kind": "registry", "hive": "hkcu", "key": KEY, "recursive": true
    });
    finding["archive_path"] = path.into();
    finding["size"] = reg.len().into();
    finding["blake3"] = blake3::hash(&reg).to_hex().to_string().into();
    let list = r#"{"Sources":[{"Packages":[{"PackageIdentifier":"Git.Git"}],
        "SourceDetails":{"Name":"winget"}}]}"#;
    pc.export(
        PROGRAMS,
        "winget",
        &[("winget/winget.json", list.as_bytes())],
    );
    let xml = b"<WLANProfile><name>Home</name></WLANProfile>";
    pc.export(WIFI, "wifi", &[("wifi/home.xml", xml)]);
    pc.export(DRIVERS, "drivers", &[("drivers/a/a.inf", b"inf")]);
    pc
}

/// The steps that have begun, by the events.
fn phases(runner: &Runner<'_>) -> Vec<RestorePhase> {
    let events = runner.events().into_iter();
    let phase = |event| match event {
        Event::RestorePhaseStarted { phase } => Some(phase),
        _ => None,
    };
    events.filter_map(phase).collect()
}

#[test]
fn programs_come_first_and_drivers_last() {
    let pc = pc();
    let system = leak(FakeSystem::installed(&[]));
    let registry = Same(system);
    let done = sk_core::win::elevation::ElevatedOutcome::default();
    let mut runner = Runner::new(&pc);
    runner.system = &system;
    runner.registry = &registry;
    runner.elevation = MockBroker::new().with_result(Ok(done));
    let before_move = |_: &Path, _: &Path| {
        system.calls.lock().unwrap().push("file".to_owned());
        Ok(())
    };
    runner.before_move = &before_move;
    let report = runner.run_steps(&pc.open(), &plan_of(&pc), ALL);
    let mut calls = system.calls();
    calls.dedup();
    let expected = ["list", "winget Git.Git", "file", "registry", "netsh Home"];
    assert_eq!(calls, expected);
    assert_eq!(runner.elevation.tasks().len(), 1);
    use RestorePhase::{Drivers, Files, Programs, Registry, Wifi};
    let expected = [Programs, Files, Registry, Wifi, Drivers];
    assert_eq!(phases(&runner), expected);
    let last = records(&pc, &report).pop().unwrap();
    assert_eq!(last.0, JournalAction::InstallDrivers);
    let steps = &report.steps;
    let steps = [
        steps.programs,
        steps.files,
        steps.registry,
        steps.wifi,
        steps.drivers,
    ];
    assert_eq!(steps, [StepStatus::Done; 5]);
    assert!(report.not_restored.is_empty() && report.errors.is_empty());

    // A rollback removes the file and leaves the rest.
    let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let ctx = RestoreContext {
        env: &pc.env,
        data_dir: &data_dir(&pc),
        elevation: &MockBroker::new(),
        retry_locked: Default::default(),
        events,
        cancel: CancellationToken::new(),
    };
    let calls = system.calls().len();
    let log = log(&pc, &report);
    let rollback = async { Ok(rollback_files(&log, &ctx).await.unwrap()) };
    let rollback = sk_system::block_on(rollback).unwrap();
    assert_eq!(rollback.status, RollbackStatus::Finished);
    assert!(!pc.at("a.txt").exists());
    assert_eq!(system.calls().len(), calls);
}

#[test]
fn after_a_stop_the_later_steps_are_only_counted() {
    let pc = pc();
    let mut system = FakeSystem::installed(&[]);
    system.cancel_at = Some("Git.Git");
    let system = leak(system);
    let mut runner = Runner::new(&pc);
    runner.system = &system;
    runner.cancel = system.cancel.clone();
    let report = runner.run_steps(&pc.open(), &plan_of(&pc), ALL);
    assert_eq!(phases(&runner), [RestorePhase::Programs]);
    assert_eq!(system.calls(), ["list", "winget Git.Git"]);
    assert_eq!(report.status, RestoreStatus::Cancelled);
    assert_eq!(report.steps.programs, StepStatus::Cancelled);
    let steps = &report.steps;
    let later = [steps.files, steps.registry, steps.wifi, steps.drivers];
    assert_eq!(later, [StepStatus::NotRun; 4]);
    assert_eq!(report.files.not_tried, 1);
    assert_eq!(report.registry.not_tried, 1);
    assert_eq!(report.wifi[0].result, WifiOutcome::NotTried);
    for finding in [PROGRAMS, OTHER, WIFI, DRIVERS] {
        assert_eq!(reasons(&report, finding), [Code::Cancelled], "{finding}");
    }
    assert!(!pc.at("a.txt").exists());
}

/// Its drive was removed.
#[test]
fn a_backup_that_is_gone_ends_the_restore() {
    let pc = pc();
    let system = leak(FakeSystem::installed(&[]));
    let backup = pc.open();
    let plan = plan_of(&pc);
    fs::rename(pc.backup(), pc.dir.path().join("away")).unwrap();
    let mut runner = Runner::new(&pc);
    runner.system = &system;
    let report = runner.run_steps(&backup, &plan, only(WIFI));
    assert_eq!(report.status, RestoreStatus::Interrupted);
    assert_eq!(report.steps.wifi, StepStatus::Failed);
    assert_eq!(reasons(&report, WIFI), [Code::BackupUnavailable]);
    assert!(system.calls().is_empty());
}
