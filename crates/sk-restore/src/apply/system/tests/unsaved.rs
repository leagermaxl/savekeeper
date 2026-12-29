//! Steps for which the backup was made without anything (SPEC-13 §4.6).

use super::*;
use crate::plan::UnsavedReason;

const LIST: &str = "a3";

/// A backup with these exports, all with the same result.
fn pc(exports: &[(&str, &str)], status: &str) -> Pc {
    let mut pc = Pc::new();
    for (id, exporter) in exports {
        pc.export(id, exporter, &[])["status"] = status.into();
    }
    pc
}

fn restore(pc: &Pc, step: &str, system: FakeSystem) -> RestoreReport {
    let system = leak(system);
    let report = run(pc, &system, MockBroker::new(), &plan_of(pc), only(step));
    assert!(system.calls().is_empty());
    report
}

fn status(report: &RestoreReport, step: &str) -> StepStatus {
    match step {
        PROGRAMS => report.steps.programs,
        WIFI => report.steps.wifi,
        _ => report.steps.drivers,
    }
}

#[test]
fn a_step_without_its_export_is_not_done() {
    for (value, words, reason) in [
        ("failed", "the export failed", UnsavedReason::Failed),
        (
            "unavailable",
            "nothing to export, or the other computer could not do it",
            UnsavedReason::Unavailable,
        ),
        (
            "elevation_denied",
            "administrator rights",
            UnsavedReason::ElevationDenied,
        ),
    ] {
        for (step, exporter) in [(PROGRAMS, "winget"), (WIFI, "wifi"), (DRIVERS, "drivers")] {
            let pc = pc(&[(step, exporter)], value);
            let report = restore(&pc, step, FakeSystem::default());
            assert_eq!(status(&report, step), StepStatus::NotSaved);
            assert_eq!(report.status, RestoreStatus::Finished);
            assert_eq!(codes(&report), [Code::NotSaved]);
            assert_eq!(report.errors[0].finding_id, Some(id(step)));
            assert!(report.errors[0].message.contains(words), "{value}");
            assert_eq!(report.errors[0].not_saved_reason, Some(reason));
            assert_eq!(report.not_restored[0].not_saved_reason, Some(reason));
            let json = serde_json::to_value(&report).unwrap();
            assert_eq!(json["not_restored"][0]["not_saved_reason"], value);
            assert_eq!(reasons(&report, step), [Code::NotSaved]);
        }
    }
}

#[test]
fn the_list_of_other_programs_is_named_too() {
    // Alone, and with a list of packages that is fine.
    let alone = pc(&[(LIST, "programs")], "failed");
    let report = restore(&alone, PROGRAMS, FakeSystem::default());
    assert_eq!(report.steps.programs, StepStatus::NotSaved);
    assert_eq!(reasons(&report, LIST), [Code::NotSaved]);

    let mut both = pc(&[(LIST, "programs")], "failed");
    let list = br#"{"Sources":[]}"#;
    both.export(PROGRAMS, "winget", &[("winget/winget.json", list)]);
    let report = restore(&both, PROGRAMS, FakeSystem::default());
    assert_eq!(report.steps.programs, StepStatus::Done);
    assert_eq!(codes(&report), [Code::NotSaved]);
    assert_eq!(reasons(&report, LIST), [Code::NotSaved]);
    assert!(reasons(&report, PROGRAMS).is_empty());
}

/// Only the requested steps say something, and a part that is saved is restored.
#[test]
fn a_saved_part_is_restored() {
    let mut pc = pc(&[(DRIVERS, "drivers")], "failed");
    let xml = b"<WLANProfile><name>Home</name></WLANProfile>";
    pc.export(WIFI, "wifi", &[("wifi/home.xml", xml)])["status"] = "failed".into();
    let system = leak(FakeSystem::default());
    let report = run(&pc, &system, MockBroker::new(), &plan_of(&pc), only(WIFI));
    assert_eq!(system.calls(), ["netsh Home"]);
    assert_eq!(report.wifi[0].result, WifiOutcome::Added);
    assert_eq!(report.steps.wifi, StepStatus::Done);
    assert_eq!(codes(&report), [Code::NotSaved]);
    assert_eq!(reasons(&report, WIFI), [Code::NotSaved]);
    assert!(reasons(&report, DRIVERS).is_empty());
}

/// The user stops the restore during the programs.
#[test]
fn a_stop_does_not_hide_it() {
    let mut pc = pc(&[(WIFI, "wifi"), (DRIVERS, "drivers")], "failed");
    let list = br#"{"Sources":[{"Packages":[{"PackageIdentifier":"Git.Git"}],
        "SourceDetails":{"Name":"winget"}}]}"#;
    pc.export(PROGRAMS, "winget", &[("winget/winget.json", list)]);
    let system = leak(FakeSystem {
        cancel_at: Some("Git.Git"),
        ..FakeSystem::installed(&[])
    });
    let steps = ApplySteps {
        wifi: true,
        drivers: true,
        ..only(PROGRAMS)
    };
    let report = run(&pc, &system, MockBroker::new(), &plan_of(&pc), steps);
    assert_eq!(report.status, RestoreStatus::Cancelled);
    assert_eq!(report.steps.wifi, StepStatus::NotRun);
    for finding in [WIFI, DRIVERS] {
        assert_eq!(reasons(&report, finding), [Code::NotSaved]);
    }
}
