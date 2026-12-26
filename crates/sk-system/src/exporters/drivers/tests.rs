//! Tests of the `drivers` exporter on a fake `pnputil`. No test starts the real
//! `pnputil /export-driver`: the exporter has no way to do it.

use sk_core::config::SystemConfig;
use sk_core::win::elevation::{ElevationBroker, MockBroker};

use super::*;
use crate::cmd::FakeCmdRunner;
use crate::exporter::ExportedFile;
use crate::exporters::test_util::temp_dir;

/// `pnputil /enum-drivers` on ru-RU (decoded): localized labels, `oem<N>.inf` values.
const ENUM_RU: &str = "Служебная программа PnP (Майкрософт)\r\n\r\n\
Опубликованное имя:     oem50.inf\r\n\
Исходное имя:      adafruitcircuitplayground.inf\r\n\
Имя поставщика:      Adafruit Industries LLC\r\n\r\n\
Опубликованное имя:     oem113.inf\r\n\
Исходное имя:      amdacpbus.inf\r\n\r\n\
Published Name:     OEM7.INF\r\n\
Original Name:      oemsetup.inf\r\n";

fn exporter(runner: FakeCmdRunner) -> (DriversExporter, Arc<FakeCmdRunner>) {
    let runner = Arc::new(runner);
    (DriversExporter::with_runner(runner.clone()), runner)
}

/// The outcome of an elevated export of two packages into `dir`, files included.
fn write_outcome(dir: &Path, exit_code: i32) -> ElevatedOutcome {
    let mut files = Vec::new();
    for (folder, inf) in [
        ("oem2.inf_amd64_bb", "oem2.inf"),
        ("oem1.inf_amd64_aa", "oem1.inf"),
    ] {
        let folder = dir.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        for (name, content) in [(inf, "[Version]\r\n"), ("driver.sys", "MZ")] {
            std::fs::write(folder.join(name), content).unwrap();
            files.push(folder.join(name));
        }
    }
    ElevatedOutcome {
        exit_code,
        stdout_tail: "Exporting driver package...".to_owned(),
        files,
    }
}

#[test]
fn published_names_are_counted_without_localized_labels() {
    let names = published_names(ENUM_RU);
    assert_eq!(
        names.into_iter().collect::<Vec<_>>(),
        ["oem113.inf", "oem50.inf", "oem7.inf"]
    );
    assert!(published_names("oem.inf oemx1.inf oem1.inf.bak").is_empty());
}

#[test]
fn probe_without_admin_needs_elevation_with_the_estimate() {
    let env = Environment::fake(Path::new("/fake"));
    let (exporter, runner) = exporter(FakeCmdRunner::new().output(PNPUTIL_EXE, 0, ENUM_RU));
    assert_eq!(
        exporter.probe(&env),
        Availability::NeedsElevation {
            estimated_bytes: Some(3 * ESTIMATE_BYTES_PER_DRIVER)
        }
    );
    assert_eq!(
        runner.calls(),
        [(PNPUTIL_EXE.to_owned(), vec!["/enum-drivers".to_owned()])]
    );
}

#[test]
fn probe_with_admin_is_available_and_failures_leave_the_size_unknown() {
    let mut env = Environment::fake(Path::new("/fake"));
    env.is_elevated = true;
    let (ok, _) = exporter(FakeCmdRunner::new().output(PNPUTIL_EXE, 0, ENUM_RU));
    assert_eq!(
        ok.probe(&env),
        Availability::Available {
            estimated_bytes: Some(3 * ESTIMATE_BYTES_PER_DRIVER),
            details: BTreeMap::from([("drivers".to_owned(), "3".to_owned())]),
        }
    );

    let (failed, _) = exporter(FakeCmdRunner::new().output(PNPUTIL_EXE, 1, ""));
    assert_eq!(
        failed.probe(&env),
        Availability::Available {
            estimated_bytes: None,
            details: BTreeMap::new(),
        }
    );

    env.is_elevated = false;
    let (slow, _) = exporter(FakeCmdRunner::new().on(PNPUTIL_EXE, |_| Err(ExportError::Timeout)));
    assert_eq!(
        slow.probe(&env),
        Availability::NeedsElevation {
            estimated_bytes: None
        }
    );
}

#[cfg(not(windows))]
#[test]
fn detect_off_windows_is_unavailable() {
    let env = Environment::fake(Path::new("/fake"));
    let (exporter, runner) = exporter(FakeCmdRunner::new().output(PNPUTIL_EXE, 0, ENUM_RU));
    assert_eq!(exporter.detect(&env), unavailable(NOT_WINDOWS));
    assert!(runner.calls().is_empty());
}

#[test]
fn plan_requires_elevation_with_third_party_params() {
    let env = Environment::fake(Path::new("/fake"));
    let exporter = DriversExporter::new();
    let avail = Availability::NeedsElevation {
        estimated_bytes: None,
    };
    let finding = exporter.plan(&env, &avail).unwrap();
    assert!(finding.requires_elevation);
    assert_eq!(finding.category, Category::SystemSettings);
    assert_eq!(finding.sensitivity, Sensitivity::None);
    assert_eq!(finding.title, TITLE);
    assert_eq!(
        finding.target,
        sk_core::model::Target::SystemExport {
            exporter_id: ID.to_owned(),
            params: serde_json::json!({ "only_third_party": true }),
        }
    );
    let available = Availability::Available {
        estimated_bytes: None,
        details: BTreeMap::new(),
    };
    assert!(!exporter.plan(&env, &available).unwrap().requires_elevation);
    assert!(exporter.plan(&env, &unavailable(NOT_WINDOWS)).is_none());
}

/// `pnputil` must not write as administrator into a folder of the user, so there is no
/// direct export, not even with administrator rights.
#[tokio::test]
async fn run_starts_nothing_even_when_elevated() {
    let dir = temp_dir();
    let (events, _rx) = tokio::sync::mpsc::unbounded_channel();
    for (elevated, is_elevated) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut env = Environment::fake(dir.path());
        env.is_elevated = is_elevated;
        let (exporter, runner) = exporter(FakeCmdRunner::new().output(PNPUTIL_EXE, 0, ""));
        let target = dir.path().join("out");
        let ctx = ExportContext {
            env: &env,
            target_dir: &target,
            cancel: &CancellationToken::new(),
            events: &events,
            elevated,
            config: &SystemConfig::default(),
        };
        let err = exporter.run(&ctx, &default_params()).await.unwrap_err();
        assert!(matches!(err, ExportError::NeedsElevation), "{err:?}");
        assert!(runner.calls().is_empty());
        assert!(!target.exists());
    }
}

#[tokio::test]
async fn elevated_outcome_becomes_the_export_result() {
    let hash = |content: &[u8]| blake3::hash(content).to_hex().to_string();
    let file = |folder: &str, name: &str, content: &[u8]| ExportedFile {
        rel_path: Path::new(folder).join(name),
        bytes: content.len() as u64,
        blake3: hash(content),
    };
    let inf = b"[Version]\r\n";
    let files = vec![
        file("oem1.inf_amd64_aa", "driver.sys", b"MZ"),
        file("oem1.inf_amd64_aa", "oem1.inf", inf),
        file("oem2.inf_amd64_bb", "driver.sys", b"MZ"),
        file("oem2.inf_amd64_bb", "oem2.inf", inf),
    ];
    let exit_code_warning = warning(
        ISSUE_EXIT_CODE,
        BTreeMap::from([("code".to_owned(), "5".to_owned())]),
    );
    for (code, warnings) in [(0, vec![]), (5, vec![exit_code_warning])] {
        let dir = temp_dir();
        let out_dir = dir.path().join(ID);
        let (exporter, runner) = exporter(FakeCmdRunner::new());
        let cancel = CancellationToken::new();
        let broker = MockBroker::new().with_result(Ok(write_outcome(&out_dir, code)));
        let task = exporter.elevated_task(&out_dir).unwrap();
        let (events, _rx) = tokio::sync::mpsc::unbounded_channel();
        let outcome = broker.run(task, events, cancel.clone()).await.unwrap();

        let result = exporter
            .elevated_result(&out_dir, &outcome, &cancel)
            .unwrap();

        assert_eq!(
            result,
            ExportResult {
                files: files.clone(),
                warnings,
                restore_hint: RestoreHint::Command {
                    program: "pnputil".to_owned(),
                    args: ["/add-driver", "*.inf", "/subdirs", "/install"]
                        .map(str::to_owned)
                        .to_vec(),
                },
            }
        );
        assert_eq!(
            broker.tasks(),
            [ElevatedTask::ExportDrivers {
                out_dir: out_dir.clone()
            }]
        );
        assert!(runner.calls().is_empty());
    }
}

#[test]
fn elevated_outcome_errors() {
    let dir = temp_dir();
    let (exporter, _) = exporter(FakeCmdRunner::new());
    let cancel = CancellationToken::new();
    let result = |outcome: &ElevatedOutcome| exporter.elevated_result(dir.path(), outcome, &cancel);

    let err = result(&ElevatedOutcome::default()).unwrap_err();
    assert!(matches!(err, ExportError::NotAvailable), "{err:?}");

    let err = result(&ElevatedOutcome {
        exit_code: 2,
        stdout_tail: "access denied".to_owned(),
        files: Vec::new(),
    })
    .unwrap_err();
    assert!(
        matches!(&err, ExportError::ProcessFailed { code: 2, stderr } if stderr == "access denied"),
        "{err:?}"
    );

    for (file, kind) in [
        (dir.path().join("gone.inf"), io::ErrorKind::NotFound),
        (
            dir.path().with_file_name("other.inf"),
            io::ErrorKind::InvalidData,
        ),
        // Outside as well, although `strip_prefix` succeeds.
        (dir.path().join("..").join("x"), io::ErrorKind::InvalidData),
        (
            dir.path().join("a").join("..").join("..").join("x"),
            io::ErrorKind::InvalidData,
        ),
        (dir.path().to_path_buf(), io::ErrorKind::InvalidData),
    ] {
        let err = result(&ElevatedOutcome {
            files: vec![file],
            ..ElevatedOutcome::default()
        })
        .unwrap_err();
        assert!(
            matches!(&err, ExportError::Io(e) if e.kind() == kind),
            "{err:?}"
        );
    }

    let outcome = write_outcome(dir.path(), 0);
    cancel.cancel();
    let err = result(&outcome).unwrap_err();
    assert!(matches!(err, ExportError::Cancelled), "{err:?}");
}

/// `pnputil /enum-drivers` (no administrator rights needed) answers within the
/// `detect` budget; the export itself is never started here.
#[cfg(windows)]
#[tokio::test]
async fn detect_on_this_machine_is_fast() {
    let env = Environment::detect().unwrap();
    sk_testkit::in_time(Duration::from_millis(700), async || {
        let started = std::time::Instant::now();
        let avail = DriversExporter::new().detect(&env);
        let elapsed = started.elapsed();
        if env.is_elevated {
            assert!(matches!(avail, Availability::Available { .. }), "{avail:?}");
        } else {
            assert!(
                matches!(avail, Availability::NeedsElevation { .. }),
                "{avail:?}"
            );
        }
        elapsed
    })
    .await;
}
