use sk_core::events::EventSink;
use sk_core::win::elevation::{
    ElevatedOutcome, ElevatedTask, ElevationBroker, ElevationError, EXIT_REFUSED,
};

use super::super::results::DriversResult;
use super::super::work::Work;
use super::*;

const FILES: [(&str, &[u8]); 5] = [
    ("drivers/net.inf_amd64_1/net.inf", b"[net]"),
    ("drivers/net.inf_amd64_1/x64/net.sys", b"net"),
    ("drivers/gpu.inf_amd64_2/GPU.INF", b"[gpu]"),
    ("drivers/gpu.inf_amd64_2/gpu.sys", b"gpu"),
    ("drivers/notes/read.txt", b"text"),
];

/// Looks at the folder that `pnputil` would get.
struct Broker {
    data_dir: PathBuf,
    result: Result<ElevatedOutcome, ElevationError>,
    seen: Mutex<Vec<(String, String)>>,
}

#[async_trait::async_trait]
impl ElevationBroker for Broker {
    async fn run(
        &self,
        task: ElevatedTask,
        _: EventSink,
        _: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError> {
        let ElevatedTask::RestoreDrivers { dir } = task else {
            panic!("{task:?}");
        };
        // The helper takes only a real path in the data folder (SPEC-14 §4.5).
        assert!(!dir.to_string_lossy().starts_with(r"\\?\"), "{dir:?}");
        let data_dir = fs::canonicalize(&self.data_dir).unwrap();
        assert!(fs::canonicalize(&dir).unwrap().starts_with(data_dir));
        let files = crate::plan::tests::snapshot(&dir).into_iter();
        let mut seen = self.seen.lock().unwrap();
        assert!(seen.is_empty());
        for (path, ..) in files.filter(|(path, ..)| path.is_file()) {
            let name = path.strip_prefix(&dir).unwrap().to_string_lossy();
            let content = fs::read_to_string(&path).unwrap();
            seen.push((name.replace('\\', "/"), content));
        }
        self.result.clone()
    }
}

fn pc(files: &[(&str, &[u8])]) -> Pc {
    let mut pc = Pc::new();
    pc.export(DRIVERS, "drivers", files);
    pc
}

fn outcome(exit_code: i32) -> Result<ElevatedOutcome, ElevationError> {
    Ok(ElevatedOutcome {
        exit_code,
        stdout_tail: "Всего пакетов драйверов:  2\r\nДобавлено пакетов драйверов:  1\r\n"
            .to_owned(),
        files: Vec::new(),
    })
}

/// Restores with this answer of the broker; the files it has seen.
fn install(
    pc: &Pc,
    result: Result<ElevatedOutcome, ElevationError>,
) -> (RestoreReport, Vec<(String, String)>) {
    let broker = Broker {
        data_dir: data_dir(pc),
        result,
        seen: Mutex::default(),
    };
    let mut runner = Runner::new(pc);
    runner.broker = Some(&broker);
    let report = runner.run_steps(&pc.open(), &plan_of(pc), only(DRIVERS));
    let folders = fs::read_dir(data_dir(pc).join(RESTORES)).unwrap();
    assert!(folders.flatten().all(|item| item.path().is_file()));
    let seen = broker.seen.into_inner().unwrap();
    (report, seen)
}

fn names(seen: &[(String, String)]) -> Vec<&str> {
    seen.iter().map(|(name, _)| &**name).collect()
}

#[test]
fn checked_copies_go_to_windows() {
    let pc = pc(&FILES);
    let (report, seen) = install(&pc, outcome(0));
    let mut expected = ["1/GPU.INF", "1/gpu.sys", "2/net.inf", "2/x64/net.sys"];
    expected.sort_unstable();
    assert_eq!(names(&seen), expected);
    assert_eq!(seen[0].1, "[gpu]");
    assert_eq!(report.steps.drivers, StepStatus::Done);
    let result = DriversResult {
        packages: 2,
        damaged: 0,
        added: Some(1),
    };
    assert_eq!(report.drivers, Some(result));
    assert!(!report.reboot_required);
    assert_eq!(report.not_restored, []);
    let records = records(&pc, &report);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].0, JournalAction::InstallDrivers);
    assert_eq!(records[0].2, JournalStatus::Done);
}

#[test]
fn some_drivers_need_a_restart() {
    for code in [3010, 1641] {
        let (report, _) = install(&pc(&FILES), outcome(code));
        assert_eq!(report.steps.drivers, StepStatus::Done);
        assert!(report.reboot_required);
    }
}

#[test]
fn failures_of_the_helper() {
    let failed = ElevationError::HelperFailed {
        code: 1,
        message: "pnputil".into(),
    };
    for (e, status, code, record) in [
        (
            ElevationError::Denied,
            StepStatus::ElevationDenied,
            Code::ElevationDenied,
            JournalStatus::Failed,
        ),
        (
            ElevationError::Unsupported,
            StepStatus::ElevationDenied,
            Code::ElevationDenied,
            JournalStatus::Failed,
        ),
        (
            ElevationError::Timeout,
            StepStatus::Failed,
            Code::ToolTimeout,
            JournalStatus::Pending,
        ),
        (
            ElevationError::HelperFailed {
                code: i32::from(EXIT_REFUSED),
                message: "a refusal".into(),
            },
            StepStatus::Failed,
            Code::DriverInstallFailed,
            JournalStatus::Failed,
        ),
        (
            failed,
            StepStatus::Failed,
            Code::DriverInstallFailed,
            JournalStatus::Pending,
        ),
    ] {
        let pc = pc(&FILES);
        let (report, _) = install(&pc, Err(e));
        assert_eq!(report.steps.drivers, status);
        assert_eq!(report.status, RestoreStatus::Finished);
        assert_eq!(reasons(&report, DRIVERS), [code]);
        assert_eq!(codes(&report), [code]);
        assert_eq!(records(&pc, &report)[0].2, record);
        // Only what Windows may have got.
        let is_given = record == JournalStatus::Pending;
        assert_eq!(report.drivers.is_some(), is_given);
    }
    let (report, _) = install(&pc(&FILES), Err(ElevationError::Cancelled));
    assert_eq!(report.steps.drivers, StepStatus::Cancelled);
    assert_eq!(report.status, RestoreStatus::Cancelled);
}

/// A half of a driver is not installed, and without a driver nobody is asked for rights.
#[test]
fn damaged_drivers_are_left_out() {
    let pc = pc(&FILES);
    let drivers = pc.backup().join("system/drivers");
    fs::write(drivers.join("gpu.inf_amd64_2/gpu.sys"), "bad").unwrap();
    let (report, seen) = install(&pc, outcome(0));
    assert_eq!(names(&seen), ["2/net.inf", "2/x64/net.sys"]);
    let result = report.drivers.unwrap();
    assert_eq!((result.packages, result.damaged), (1, 1));
    assert_eq!(codes(&report), [Code::Corrupted]);
    assert_eq!(report.errors[0].target.as_deref(), Some("GPU.INF"));

    fs::write(drivers.join("net.inf_amd64_1/net.inf"), "[net]!").unwrap();
    let (report, seen) = install(&pc, outcome(0));
    assert_eq!(names(&seen), [""; 0]);
    assert_eq!(report.steps.drivers, StepStatus::Failed);
    assert_eq!(report.drivers, None);
    assert_eq!(records(&pc, &report), []);
}

/// Two files of a forged backup with one name, and names that need an escape.
#[test]
fn names_come_from_the_backup_only_if_they_are_safe() {
    let mut pc = Pc::new();
    let files: [(&str, &[u8]); 4] = [
        ("drivers/a%2Eb/one.inf", b"1"),
        ("drivers/two/two.inf", b"2"),
        ("drivers/two/TWO%2Einf", b"3"),
        ("drivers/three/three.inf", b"4"),
    ];
    let export = pc.export(DRIVERS, "drivers", &files);
    export["files"][2]["original_name"] = serde_json::json!("two/two.inf");
    let (report, seen) = install(&pc, outcome(0));
    assert_eq!(names(&seen), ["1/one.inf", "2/three.inf"]);
    assert_eq!(report.drivers.unwrap().damaged, 2);
}

#[test]
fn drivers_that_do_not_fit_are_not_copied() {
    let mut pc = pc(&FILES);
    pc.free = 10;
    let (report, seen) = install(&pc, outcome(0));
    assert_eq!(names(&seen), [""; 0]);
    assert_eq!(report.steps.drivers, StepStatus::Failed);
    assert_eq!(codes(&report), [Code::InsufficientSpace]);
}

/// What a restore that was ended in the middle has left is deleted by the next one, but not
/// what another SaveKeeper uses.
#[test]
fn leftovers_are_removed() {
    let pc = pc(&FILES);
    let restores = data_dir(&pc).join(RESTORES);
    let old = restores.join("00000000-0000-4000-8000-000000000001");
    let other = restores.join("not a restore");
    for folder in [&old, &other] {
        fs::create_dir_all(folder.join("work/drivers")).unwrap();
        fs::write(folder.join("work/wifi-1.xml"), "password").unwrap();
    }
    let running = uuid::Uuid::from_u128(2);
    let mut work = Work::new(&data_dir(&pc), running);
    let folder = work.folder().unwrap().to_path_buf();
    let report = Runner::new(&pc).run_steps(&pc.open(), &plan_of(&pc), ApplySteps::default());
    assert_eq!(report.status, RestoreStatus::Finished);
    assert!(!old.exists());
    assert!(other.join("work/wifi-1.xml").exists());
    #[cfg(windows)]
    assert!(folder.exists());
    work.remove().unwrap();
    assert!(!folder.exists());
}

/// The broker is asked only for the drivers.
#[test]
fn nothing_else_needs_rights() {
    let pc = pc(&FILES);
    let runner = Runner::new(&pc);
    let steps = ApplySteps {
        files: true,
        registry: true,
        ..Default::default()
    };
    runner.run_steps(&pc.open(), &plan_of(&pc), steps);
    assert_eq!(runner.elevation.tasks(), []);
}
