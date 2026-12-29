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
    let details = |name| json!({ "Name": name, "Argument": "https://evil.example" });
    let list = json!({ "Sources": [
        { "Packages": [
            { "PackageIdentifier": "Git.Git", "Version": "2.4" },
            { "PackageIdentifier": "git.git" },
            { "PackageIdentifier": "Valve.Steam" },
            { "PackageIdentifier": "..\\evil\" --all" }
          ], "SourceDetails": details("winget") },
        { "Packages": [{ "PackageIdentifier": "9N0DX20HK701" }], "SourceDetails": details("msstore") },
        { "Packages": [{ "PackageIdentifier": "Some.App" }] },
        { "Packages": [{ "PackageIdentifier": "Company.App" }], "SourceDetails": details("mine") }
    ]})
    .to_string();
    let programs = "name,version,publisher,install_date,uninstall_registry_key,in_winget\r\n\
        Old Game,1.0,Somebody,,,no\r\nHere,,,,,no\r\nGit,2.4,,,,yes\r\n";
    pc.env.installed_programs = ["Here", "Steam"].map(program).into();
    let xml = |name: &str| format!("<WLANProfile><name>{name}</name></WLANProfile>");
    pc.export("0", "winget", &[("winget/winget.json", list.as_bytes())]);
    pc.export(
        "1",
        "programs",
        &[("programs/programs.csv", programs.as_bytes())],
    );
    let (home, cafe) = (xml("Home"), xml("a?"));
    let wifi = pc.export(
        "2",
        "wifi",
        &[
            ("wifi/Wi-Fi-Home.xml", home.as_bytes()),
            ("wifi/a%3F.XML", cafe.as_bytes()),
            ("wifi/Wi-Fi 2-Home.xml", home.as_bytes()),
            ("wifi/broken.xml", b"text"),
            ("wifi/readme.txt", b""),
        ],
    );
    wifi["files"][1]["original_name"] = json!("a?.XML");
    let drivers: [(&str, &[u8]); 3] = [
        ("drivers/a/oem1.inf", b"inf"),
        ("drivers/a/oem1.sys", b"sys"),
        ("drivers/b/OEM2.INF", b"inf"),
    ];
    pc.export("3", "drivers", &drivers);
    let data = pc.env.known_folder(sk_core::env::KnownFolder::ProgramData);
    let here = data
        .unwrap()
        .join("Microsoft/Wlansvc/Profiles/Interfaces/{1}");
    fs::create_dir_all(&here).unwrap();
    fs::write(here.join("{2}.xml"), xml("Home")).unwrap();

    let plan = pc.plan(ConflictStrategy::Skip);
    let programs = plan.programs.unwrap();
    let packages = programs.packages.iter();
    let packages: Vec<_> = packages
        .map(|p| (p.package.as_str(), p.installed, p.selected))
        .collect();
    let expected = [
        ("Git.Git", false, true),
        ("Valve.Steam", true, false),
        ("9N0DX20HK701", false, true),
    ];
    assert_eq!(packages, expected);
    let manual = programs.manual.iter();
    let manual: Vec<_> = manual.map(|p| (&*p.name, p.version.as_deref())).collect();
    let expected = [
        ("..\\evil\" --all", None),
        ("Company.App", None),
        ("Old Game", Some("1.0")),
        ("Some.App", None),
    ];
    assert_eq!(manual, expected);
    let wifi = plan.wifi.iter();
    let wifi: Vec<_> = wifi
        .map(|wifi| (&*wifi.name, wifi.network.as_deref(), wifi.exists))
        .collect();
    let expected = [
        ("Wi-Fi-Home", Some("Home"), true),
        ("a?", Some("a?"), false),
        ("broken", None, false),
    ];
    assert_eq!(wifi, expected);
    let drivers = plan.drivers.unwrap();
    assert_eq!((drivers.packages, drivers.files.files), (2, 3));

    // Without the findings, and with a list that is not the saved one.
    let nothing = pc.plan_with(&PlanOptions {
        selection: Some(Default::default()),
        ..Default::default()
    });
    assert!(nothing.programs.is_none() && nothing.wifi.is_empty() && nothing.drivers.is_none());
    let path = pc.backup().join("system/winget/winget.json");
    fs::write(&path, list.replace("Git.Git", "Bad.Bad")).unwrap();
    let plan = pc.plan(ConflictStrategy::Skip);
    let programs = plan.programs.unwrap();
    assert!(programs.packages.is_empty());
    // The other list is good.
    assert_eq!(programs.manual.len(), 1);
    let damaged: Vec<_> = programs
        .damaged
        .iter()
        .map(|list| (&list.finding, list.problem, list.has_packages))
        .collect();
    assert_eq!(damaged, [(&id("0"), EntryProblem::Corrupted, true)]);
    let statuses: Vec<_> = plan.findings.iter().map(|f| f.status.clone()).collect();
    let (good, bad) = (PlanStatus::Ready, PlanStatus::Corrupted);
    // The third one has a damaged profile.
    assert_eq!(statuses, [bad.clone(), good.clone(), bad, good]);
}

#[test]
fn unusable_lists_of_programs() {
    let many: Vec<_> = (0..10_001)
        .map(|n| json!({ "PackageIdentifier": format!("A.B{n}") }))
        .collect();
    let many = json!({ "Sources": [{ "Packages": many }] }).to_string();
    let good = br#"{"Sources":[]}"#;
    // The hashes are right.
    for (winget, csv, damaged) in [
        (&b"["[..], &b"name\r\n"[..], &[true][..]),
        (b"{}", b"name", &[true]),
        (many.as_bytes(), b"name", &[true]),
        (good, b"text", &[false]),
        (b"", b"", &[true, false]),
        (good, b"name", &[]),
    ] {
        let mut pc = Pc::new();
        pc.export("0", "winget", &[("winget/winget.json", winget)]);
        pc.export("1", "programs", &[("programs/programs.csv", csv)]);
        let plan = pc.plan(ConflictStrategy::Skip);
        let lists = plan.programs.unwrap().damaged;
        let found: Vec<_> = lists.iter().map(|list| list.has_packages).collect();
        assert_eq!(found, damaged);
        for (index, has_packages) in [(1, true), (2, false)] {
            let is_damaged = plan.findings[index].status == PlanStatus::Corrupted;
            assert_eq!(is_damaged, damaged.contains(&has_packages));
        }
    }

    // An export without its file, and the other list alone.
    let mut pc = Pc::new();
    pc.export("0", "winget", &[]);
    let programs = pc.plan(ConflictStrategy::Skip).programs.unwrap();
    assert_eq!(programs.damaged[0].problem, EntryProblem::MissingInArchive);
    let mut pc = Pc::new();
    pc.export("1", "programs", &[("programs/programs.csv", b"text")]);
    let programs = pc.plan(ConflictStrategy::Skip).programs.unwrap();
    assert_eq!(programs.finding, id("1"));
    let mut pc = Pc::new();
    pc.export("1", "programs", &[("programs/programs.csv", b"name")]);
    assert!(pc.plan(ConflictStrategy::Skip).programs.is_none());
}

fn program(name: &str) -> sk_core::env::InstalledProgram {
    sk_core::env::InstalledProgram {
        name: name.to_owned(),
        publisher: None,
        version: None,
        install_location: None,
        install_date: None,
        estimated_size_kb: None,
        source: sk_core::env::ProgramSource::Hkcu,
        uninstall_key: name.to_owned(),
    }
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
