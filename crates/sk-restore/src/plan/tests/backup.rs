//! The check of the backup, its exports, and running programs.

use super::*;
use crate::reg_file::tests::KEY;

fn verified() -> PlanOptions {
    PlanOptions {
        verify_hashes: true,
        ..Default::default()
    }
}

#[test]
fn damaged_files_do_not_hide_others() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{DOCUMENTS}\Other");
    for name in ["good", "changed", "short", "long", "no hash"] {
        pc.save(ID, name, "saved");
    }
    pc.entry(ID, "file", "missing", "saved");
    pc.save(ID, "last", "saved");
    pc.save(OTHER, "good", "saved");
    let files = pc.backup().join("files").join(ID);
    for (name, content) in [("changed", "SAVED"), ("short", "save"), ("long", "saved!")] {
        fs::write(files.join(name), content).unwrap();
    }
    pc.manifest["entries"][4]["blake3"] = Value::Null;
    let plan = pc.plan_with(&verified());
    let finding = &plan.findings[0];
    assert_eq!(finding.status, PlanStatus::Corrupted);
    let problems = finding.failed.iter();
    let problems: Vec<_> = problems.map(|f| (&f.entry[23..], f.problem)).collect();
    assert_eq!(
        problems,
        [
            ("changed", EntryProblem::Corrupted),
            ("short", EntryProblem::Corrupted),
            ("long", EntryProblem::Corrupted),
            ("no hash", EntryProblem::Corrupted),
            ("missing", EntryProblem::MissingInArchive),
        ]
    );
    assert_eq!(finding.actions.create.files, 2);
    assert_eq!(finding.actions.failed.files, 5);
    assert_eq!(plan.findings[1].status, PlanStatus::Ready);
    // Without the check nothing is read.
    let plan = pc.plan_with(&PlanOptions::default());
    assert_eq!(plan.findings[0].status, PlanStatus::Ready);
    assert_eq!(plan.findings[0].actions.create.files, 7);
}

/// The damage is reported, but such a finding has nothing else to count.
#[test]
fn findings_without_a_place_are_checked_too() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{ONEDRIVE}\Game");
    pc.save(OTHER, "good", "saved");
    pc.entry(OTHER, "file", "missing", "saved");
    let plan = pc.plan_with(&verified());
    let finding = &plan.findings[1];
    assert!(matches!(finding.status, PlanStatus::Unresolved { .. }));
    let expected = PlanActionsSummary {
        failed: ActionCount { files: 1, bytes: 5 },
        ..Default::default()
    };
    assert_eq!(finding.actions, expected);
    assert_eq!(finding.failed.len(), 1);
}

#[test]
fn only_selected_files_are_checked() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{DOCUMENTS}\Other");
    pc.entry(ID, "file", "missing", "saved");
    pc.save(OTHER, "good", "saved");
    let mut opts = verified();
    opts.selection = Some([id(OTHER)].into());
    let plan = pc.plan_with(&opts);
    assert_eq!(plan.findings[0].status, PlanStatus::Ready);
}

#[test]
fn registry_and_exports_are_checked() {
    let mut pc = Pc::new();
    pc.manifest["findings"] = json!([]);
    let good = crate::reg_file::tests::file("\"a\"=\"b\"");
    let evil: Vec<u8> = good.iter().rev().copied().collect();
    let hash = blake3::hash(&good).to_hex().to_string();
    let target = json!({ "kind": "registry", "hive": "hkcu", "key": KEY, "recursive": true });
    let export = json!({ "kind": "system_export", "exporter_id": "hosts", "params": {} });
    for (finding, target) in [(ID, target), (OTHER, export)] {
        pc.finding(finding, r"{DOCUMENTS}")["target"] = target;
    }
    let registry = &mut pc.manifest["findings"][0];
    registry["archive_path"] = json!(format!("registry/{ID}.reg"));
    registry["size"] = json!(good.len());
    registry["blake3"] = json!(hash);
    pc.push(
        "exports",
        json!({
            "finding_id": OTHER, "exporter_id": "hosts", "params": {},
            "files": [{ "archive_path": "system/hosts/hosts", "size": good.len(), "blake3": hash }],
            "status": "complete", "elevated": false
        }),
    );
    for folder in ["registry", "system/hosts"] {
        fs::create_dir_all(pc.backup().join(folder)).unwrap();
    }
    let files = [format!("registry/{ID}.reg"), "system/hosts/hosts".into()];
    for (content, status) in [(good, PlanStatus::Ready), (evil, PlanStatus::Corrupted)] {
        for file in &files {
            fs::write(pc.backup().join(file), &content).unwrap();
        }
        let plan = pc.plan_with(&verified());
        let statuses: Vec<_> = plan.findings.iter().map(|f| f.status.clone()).collect();
        assert_eq!(statuses, [status.clone(), status]);
    }
}

/// Otherwise everything would look damaged.
#[test]
fn a_backup_that_is_gone_is_an_error() {
    let mut pc = Pc::new();
    pc.save(ID, "a", "saved");
    let backup = pc.open();
    fs::rename(pc.backup(), pc.dir.path().join("moved")).unwrap();
    let result = pc.try_plan(&backup, &verified());
    assert!(matches!(result, Err(RestoreError::Io { .. })));
}

#[test]
fn a_plan_can_be_cancelled() {
    let mut pc = Pc::new();
    pc.save(ID, "a", "saved");
    let backup = pc.open();
    for opts in [verified(), PlanOptions::default()] {
        opts.cancel.cancel();
        let result = pc.try_plan(&backup, &opts);
        assert!(matches!(result, Err(RestoreError::Cancelled)));
    }
}

#[test]
fn programs_wifi_and_drivers() {
    let mut pc = Pc::new();
    pc.manifest["findings"] = json!([]);
    let list = json!({ "Sources": [
        { "Packages": [
            { "PackageIdentifier": "Git.Git", "Version": "2.4" },
            { "PackageIdentifier": "Git.Git" }
          ], "SourceDetails": { "Name": "winget", "Type": "x" } },
        { "Packages": [{ "PackageIdentifier": "9N0DX20HK701" }] }
    ]});
    let exports = [
        ("winget", vec![("winget/winget.json", None)]),
        (
            "wifi",
            vec![
                ("wifi/Wi-Fi-Home.xml", None),
                ("wifi/a%3F.XML", Some("a?.XML")),
                ("wifi/readme.txt", None),
            ],
        ),
        (
            "drivers",
            vec![
                ("drivers/a/oem1.inf", None),
                ("drivers/a/oem1.sys", None),
                ("drivers/b/OEM2.INF", None),
            ],
        ),
    ];
    for (index, (exporter, files)) in exports.into_iter().enumerate() {
        let finding = format!("{index:016}");
        let target = json!({ "kind": "system_export", "exporter_id": exporter, "params": {} });
        pc.finding(&finding, "{HOME}")["target"] = target;
        let files: Vec<Value> = files
            .into_iter()
            .map(|(path, original)| {
                let path = format!("system/{path}");
                json!({ "archive_path": path, "original_name": original, "size": 3, "blake3": "" })
            })
            .collect();
        pc.push(
            "exports",
            json!({
                "finding_id": finding, "exporter_id": exporter, "params": {}, "files": files,
                "status": "complete", "elevated": false
            }),
        );
    }
    let path = pc.backup().join("system/winget/winget.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, list.to_string()).unwrap();

    let plan = pc.plan(ConflictStrategy::Skip);
    let packages = plan.programs.unwrap().packages;
    let packages: Vec<_> = packages
        .iter()
        .map(|p| (&*p.id, p.source.as_deref()))
        .collect();
    assert_eq!(
        packages,
        [("Git.Git", Some("winget")), ("9N0DX20HK701", None)]
    );
    let wifi: Vec<_> = plan.wifi.iter().map(|wifi| &*wifi.name).collect();
    assert_eq!(wifi, ["Wi-Fi-Home", "a?"]);
    let drivers = plan.drivers.unwrap();
    assert_eq!((drivers.packages, drivers.files.files), (2, 3));

    // Without the findings, and with a damaged list.
    let nothing = pc.plan_with(&PlanOptions {
        selection: Some(Default::default()),
        ..Default::default()
    });
    assert!(nothing.programs.is_none() && nothing.wifi.is_empty() && nothing.drivers.is_none());
    fs::write(&path, "[").unwrap();
    assert!(pc.plan(ConflictStrategy::Skip).programs.is_none());
}

#[test]
fn running_programs_are_named() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{DOCUMENTS}\Other");
    for finding in pc.manifest["findings"].as_array_mut().unwrap() {
        finding["app"] = json!({
            "id": "game", "name": "Game", "kind": "game", "source_ids": {}, "installed": true,
            "process_names": ["Game.exe", "launcher.exe"]
        });
    }
    pc.save(ID, "a", "saved");
    pc.save(OTHER, "a", "saved");
    pc.put("a", "saved", Duration::ZERO);
    let running = |pc: &Pc| {
        let plan = pc.plan(ConflictStrategy::Skip);
        let warnings = plan.warnings.into_iter();
        let mut running = warnings.filter(|w| matches!(w, PlanWarning::RunningApp { .. }));
        (running.next(), running.next())
    };
    assert_eq!(running(&pc), (None, None));
    pc.env.running_processes = vec!["explorer.exe".into(), "game.exe".into()];
    let warning = PlanWarning::RunningApp {
        app: "Game".into(),
        processes: vec!["game.exe".into()],
        // The other one is already in its place.
        findings: vec![id(OTHER)],
    };
    assert_eq!(running(&pc), (Some(warning), None));
}
