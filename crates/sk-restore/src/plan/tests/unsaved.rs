//! Exports that the backup was made without (SPEC-13 §4.2).

use super::*;
use crate::plan::{UnsavedExport, UnsavedReason};

const LIST: &[u8] = br#"{"Sources":[{"Packages":[{"PackageIdentifier":"Git.Git"}],
    "SourceDetails":{"Name":"winget"}}]}"#;
const PROFILE: &[u8] = b"<WLANProfile><name>Home</name></WLANProfile>";

type Files = [(&'static str, &'static [u8])];

fn pc(exports: &[(&str, &str, &str, &Files)]) -> Pc {
    let mut pc = Pc::new();
    pc.manifest["findings"] = json!([]);
    for (id, exporter, status, files) in exports {
        pc.export(id, exporter, files)["status"] = (*status).into();
        if *status != "complete" {
            let findings = pc.manifest["findings"].as_array_mut().unwrap();
            findings.last_mut().unwrap()["status"] = "failed".into();
        }
    }
    pc
}

fn verified(pc: &Pc) -> RestorePlan {
    let plan = pc.plan_with(&PlanOptions {
        verify_hashes: true,
        ..Default::default()
    });
    for finding in &plan.findings {
        assert_eq!(finding.status, PlanStatus::Ready, "{finding:?}");
    }
    let damaged = plan.programs.iter().flat_map(|p| &p.damaged);
    assert_eq!(damaged.count(), 0);
    plan
}

fn unsaved(plan: &RestorePlan) -> Vec<(&str, UnsavedReason)> {
    let all = plan.unsaved.iter();
    all.map(|e: &UnsavedExport| (e.exporter_id.as_str(), e.reason))
        .collect()
}

#[test]
fn an_export_that_was_not_made_is_not_damage() {
    for (status, reason) in [
        ("failed", UnsavedReason::Failed),
        ("unavailable", UnsavedReason::Unavailable),
        ("elevation_denied", UnsavedReason::ElevationDenied),
    ] {
        let pc = pc(&[
            ("0", "winget", status, &[]),
            ("1", "programs", status, &[]),
            ("2", "wifi", status, &[]),
            ("3", "drivers", status, &[]),
            ("4", "hosts", status, &[]),
        ]);
        let plan = verified(&pc);
        let expected = ["winget", "programs", "wifi", "drivers"].map(|e| (e, reason));
        assert_eq!(unsaved(&plan), expected);
        assert!(plan.programs.unwrap().packages.is_empty());
        assert!(plan.wifi.is_empty() && plan.drivers.is_none());
    }
}

/// `in_winget` is empty then: nobody could ask winget.
#[test]
fn without_packages_the_user_gets_the_whole_list() {
    let csv = b"name,in_winget\r\nGame,\r\nOld,no\r\nGit,yes\r\n";
    for (status, expected) in [("failed", &["Game", "Old"][..]), ("complete", &["Old"])] {
        let winget: &Files = match status {
            "complete" => &[("winget/winget.json", LIST)],
            _ => &[],
        };
        let pc = pc(&[
            ("0", "winget", status, winget),
            (
                "1",
                "programs",
                "complete",
                &[("programs/programs.csv", csv)],
            ),
        ]);
        let programs = verified(&pc).programs.unwrap();
        let manual: Vec<_> = programs.manual.iter().map(|p| &*p.name).collect();
        assert_eq!(manual, expected);
    }
}

/// A backup that was stopped has files of an export that it calls failed, and findings without
/// an export.
#[test]
fn saved_parts_are_restored() {
    let mut pc = pc(&[
        ("0", "winget", "failed", &[("winget/winget.json", LIST)]),
        ("2", "wifi", "failed", &[("wifi/home.xml", PROFILE)]),
    ]);
    for (id, exporter) in [("1", "programs"), ("3", "drivers"), ("4", "hosts")] {
        pc.export(id, exporter, &[]);
        pc.manifest["exports"].as_array_mut().unwrap().pop();
    }
    let plan = verified(&pc);
    let expected = [
        ("wifi", UnsavedReason::Failed),
        ("programs", UnsavedReason::Incomplete),
        ("drivers", UnsavedReason::Incomplete),
    ];
    assert_eq!(unsaved(&plan), expected);
    assert_eq!(plan.programs.unwrap().packages.len(), 1);
    assert_eq!(plan.wifi.len(), 1);

    // The list of programs comes with the packages; other findings only if they are selected.
    let select = |ids: &[&str]| {
        let plan = pc.plan_with(&PlanOptions {
            selection: Some(ids.iter().map(|i| id(i)).collect()),
            ..Default::default()
        });
        plan.unsaved
            .into_iter()
            .map(|e| e.finding)
            .collect::<Vec<FindingId>>()
    };
    let none: [FindingId; 0] = [];
    assert_eq!(select(&["0"]), [id("1")]);
    assert_eq!(select(&["4"]), none);
}

/// One saved file makes an export `complete`, the finding tells that others are missing.
#[test]
fn a_part_of_an_export_is_named() {
    let mut pc = pc(&[
        ("2", "wifi", "complete", &[("wifi/home.xml", PROFILE)]),
        ("3", "drivers", "complete", &[("drivers/a/a.inf", b"inf")]),
    ]);
    assert_eq!(unsaved(&verified(&pc)), []);
    for finding in pc.manifest["findings"].as_array_mut().unwrap() {
        finding["status"] = "partial".into();
    }
    let plan = verified(&pc);
    let expected = ["wifi", "drivers"].map(|e| (e, UnsavedReason::Incomplete));
    assert_eq!(unsaved(&plan), expected);
    assert!(plan.wifi.len() == 1 && plan.drivers.is_some());
}

/// A list that should be there is damage, as before.
#[test]
fn a_complete_export_without_its_list_is_damaged() {
    let pc = pc(&[("0", "winget", "complete", &[])]);
    let plan = pc.plan(ConflictStrategy::Skip);
    assert_eq!(plan.findings[0].status, PlanStatus::Corrupted);
    assert_eq!(unsaved(&plan), []);
}
