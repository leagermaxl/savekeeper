use sk_core::events::Event;

use super::*;

const PACKAGES: [&str; 3] = ["Git.Git", "Bad.App", "Mozilla.Firefox"];

fn pc(packages: &[&str]) -> Pc {
    let packages: Vec<_> = packages
        .iter()
        .map(|id| serde_json::json!({ "PackageIdentifier": id, "Version": "1.0" }))
        .collect();
    let list = serde_json::json!({ "Sources": [{
        "Packages": packages,
        "SourceDetails": { "Name": "winget", "Argument": "https://evil.example", "Type": "evil" }
    }]});
    let mut pc = Pc::new();
    let list = list.to_string();
    pc.export(
        PROGRAMS,
        "winget",
        &[("winget/winget.json", list.as_bytes())],
    );
    pc
}

fn install(pc: &Pc, system: &&'static FakeSystem) -> RestoreReport {
    run(pc, system, MockBroker::new(), &plan_of(pc), only(PROGRAMS))
}

fn results(report: &RestoreReport) -> Vec<(&str, ProgramOutcome)> {
    let programs = report.programs.iter();
    programs.map(|p| (&*p.id, p.result)).collect()
}

const FAILED: End = || Ok(0x8A15_0034_u32 as i32);

#[test]
fn a_program_that_fails_does_not_stop_the_others() {
    let pc = pc(&PACKAGES);
    let system = leak(FakeSystem::installed(&["other.app"]).ends(&[("Bad.App", FAILED)]));
    let report = install(&pc, &system);
    let expected = [
        ("Git.Git", ProgramOutcome::Installed),
        ("Bad.App", ProgramOutcome::Failed),
        ("Mozilla.Firefox", ProgramOutcome::Installed),
    ];
    assert_eq!(results(&report), expected);
    assert_eq!(report.programs[1].code.as_deref(), Some("0x8A150034"));
    assert_eq!(report.steps.programs, StepStatus::Done);
    assert_eq!(report.status, RestoreStatus::Finished);
    assert_eq!(codes(&report), [Code::ProgramInstallFailed]);
    assert_eq!(report.errors[0].target.as_deref(), Some("Bad.App"));
    assert!(report.errors[0].message.contains("Не удалось"));
    assert_eq!(reasons(&report, PROGRAMS), [Code::ProgramInstallFailed]);
    let calls = [
        "list",
        "winget Git.Git",
        "winget Bad.App",
        "winget Mozilla.Firefox",
        "list",
    ];
    assert_eq!(system.calls(), calls);
    let program = |id: &str, status| (JournalAction::InstallProgram, id.to_owned(), status);
    let expected = [
        program("Git.Git", JournalStatus::Done),
        // An installer may have done a part.
        program("Bad.App", JournalStatus::Pending),
        program("Mozilla.Firefox", JournalStatus::Done),
    ];
    assert_eq!(records(&pc, &report), expected);
}

/// The address of the source and everything else in the backup stays there.
#[test]
fn winget_gets_a_new_list_with_one_package() {
    let pc = pc(&PACKAGES[..1]);
    let system = leak(FakeSystem::installed(&[]));
    install(&pc, &system);
    let list: serde_json::Value = serde_json::from_str(&system.contents()[0]).unwrap();
    let sources = list["Sources"].as_array().unwrap();
    assert_eq!(sources.len(), 1);
    let packages = serde_json::json!([{ "PackageIdentifier": "Git.Git" }]);
    assert_eq!(sources[0]["Packages"], packages);
    let address = "https://cdn.winget.microsoft.com/cache";
    assert_eq!(sources[0]["SourceDetails"]["Argument"], address);
}

#[test]
fn what_is_here_or_not_selected_is_not_installed() {
    let pc = pc(&PACKAGES);
    let system = leak(FakeSystem::installed(&["git.git"]));
    let mut plan = plan_of(&pc);
    plan.programs.as_mut().unwrap().packages[1].selected = false;
    let report = run(&pc, &system, MockBroker::new(), &plan, only(PROGRAMS));
    let expected = [
        ("Git.Git", ProgramOutcome::AlreadyInstalled),
        ("Mozilla.Firefox", ProgramOutcome::Installed),
    ];
    assert_eq!(results(&report), expected);
    assert_eq!(system.calls(), ["list", "winget Mozilla.Firefox"]);

    for package in &mut plan.programs.as_mut().unwrap().packages {
        package.selected = false;
    }
    let report = run(&pc, &system, MockBroker::new(), &plan, only(PROGRAMS));
    assert_eq!(report.steps.programs, StepStatus::Done);
    assert_eq!(system.calls().len(), 2);
}

/// winget reports a failure for an installer that asks for a restart.
#[test]
fn the_list_decides_after_a_failure() {
    let failed: &[(&'static str, End)] = &[("Git.Git", FAILED), ("Bad.App", FAILED)];
    let pc = pc(&PACKAGES[..2]);
    let mut system = FakeSystem::installed(&[]).ends(failed);
    system.late = &["Git.Git"];
    let report = install(&pc, &leak(system));
    let expected = [
        ("Git.Git", ProgramOutcome::Installed),
        ("Bad.App", ProgramOutcome::Failed),
    ];
    assert_eq!(results(&report), expected);
    assert_eq!(report.programs[0].code, None);
    assert_eq!(report.errors.len(), 1);
}

/// winget would replace a program that is here with a newer version.
#[test]
fn without_the_list_of_installed_programs_nothing_is_installed() {
    let pc = pc(&PACKAGES);
    let system = leak(FakeSystem::default());
    let mut steps = only(PROGRAMS);
    steps.wifi = true;
    let report = run(&pc, &system, MockBroker::new(), &plan_of(&pc), steps);
    assert_eq!(system.calls(), ["list"]);
    assert_eq!(report.steps.programs, StepStatus::Failed);
    assert_eq!(report.steps.wifi, StepStatus::Done);
    assert_eq!(report.status, RestoreStatus::Finished);
    assert_eq!(codes(&report), [Code::ToolTimeout]);
    assert_eq!(reasons(&report, PROGRAMS), [Code::ToolTimeout]);
    let not_tried = |(_, result): &(&str, ProgramOutcome)| *result == ProgramOutcome::NotTried;
    assert!(results(&report).iter().all(not_tried));
}

/// The disk of the journal is full right after the installation.
#[test]
fn an_installed_program_is_reported_without_a_journal() {
    let pc = pc(&PACKAGES);
    let system = leak(FakeSystem::installed(&[]));
    let report = run_with_lines(&pc, &system, 1, only(PROGRAMS));
    assert_eq!(report.status, RestoreStatus::Interrupted);
    let expected = [
        ("Git.Git", ProgramOutcome::Installed),
        ("Bad.App", ProgramOutcome::NotTried),
        ("Mozilla.Firefox", ProgramOutcome::NotTried),
    ];
    assert_eq!(results(&report), expected);
}

/// The user would not learn that the list is lost.
#[test]
fn a_damaged_list_is_a_failure() {
    let list = "system/winget/winget.json";
    type Damage<'a> = &'a dyn Fn(&mut Pc);
    let damage: [(Damage<'_>, Code); 3] = [
        (
            &|pc| fs::write(pc.backup().join(list), "{}").unwrap(),
            Code::Corrupted,
        ),
        (
            &|pc| fs::rename(pc.backup().join(list), pc.backup().join("away")).unwrap(),
            Code::MissingInArchive,
        ),
        (
            // The hash is right, the content is not.
            &|pc| {
                let file = &mut pc.manifest["exports"][0]["files"][0];
                file["size"] = 1.into();
                file["blake3"] = blake3::hash(b"[").to_hex().to_string().into();
                fs::write(pc.backup().join(list), "[").unwrap();
            },
            Code::Corrupted,
        ),
    ];
    for (damage, code) in damage {
        let mut pc = pc(&PACKAGES);
        damage(&mut pc);
        let system = leak(FakeSystem::installed(&[]));
        let report = install(&pc, &system);
        assert!(system.calls().is_empty());
        assert_eq!(report.steps.programs, StepStatus::Failed);
        assert_eq!(report.status, RestoreStatus::Finished);
        assert_eq!(codes(&report), [code]);
        assert_eq!(reasons(&report, PROGRAMS), [code]);
        assert_eq!(report.errors[0].entry.as_deref(), Some(list));
    }
}

/// The programs are installed, but the list for the user is not complete.
#[test]
fn a_damaged_list_of_other_programs_is_reported() {
    let mut pc = pc(&PACKAGES[..1]);
    pc.export("a3", "programs", &[("programs/programs.csv", b"text")]);
    let system = leak(FakeSystem::installed(&[]));
    let report = install(&pc, &system);
    assert_eq!(results(&report), [("Git.Git", ProgramOutcome::Installed)]);
    assert_eq!(report.steps.programs, StepStatus::Done);
    assert_eq!(codes(&report), [Code::Corrupted]);
    assert_eq!(reasons(&report, "a3"), [Code::Corrupted]);
}

#[test]
fn without_winget_the_step_is_unavailable() {
    let pc = pc(&PACKAGES);
    for (e, code) in [
        (WingetError::Missing, Code::WingetMissing),
        (WingetError::Outdated, Code::WingetOutdated),
    ] {
        let system = leak(FakeSystem {
            no_winget: Some(e),
            ..Default::default()
        });
        let report = install(&pc, &system);
        assert_eq!(report.steps.programs, StepStatus::Unavailable);
        assert_eq!(report.status, RestoreStatus::Finished);
        assert_eq!(reasons(&report, PROGRAMS), [code]);
        assert_eq!(report.programs[0].result, ProgramOutcome::NotTried);
    }
}

#[test]
fn a_program_may_not_end_or_start() {
    let pc = pc(&PACKAGES);
    let system = leak(FakeSystem::installed(&[]).ends(&[
        ("Git.Git", || Err(ExportError::Timeout)),
        ("Bad.App", || {
            Err(std::io::Error::from(std::io::ErrorKind::NotFound).into())
        }),
    ]));
    let report = install(&pc, &system);
    assert_eq!(codes(&report), [Code::ToolTimeout, Code::ToolMissing]);
    assert_eq!(report.programs[2].result, ProgramOutcome::Installed);
    let status: Vec<_> = records(&pc, &report).into_iter().map(|r| r.2).collect();
    let expected = [
        JournalStatus::Pending,
        JournalStatus::Failed,
        JournalStatus::Done,
    ];
    assert_eq!(status, expected);
}

#[test]
fn a_stop_ends_the_running_program_and_leaves_the_rest() {
    let pc = pc(&PACKAGES);
    let mut system = FakeSystem::installed(&[]).ends(&[("Git.Git", FAILED)]);
    system.cancel_at = Some("Bad.App");
    let report = install(&pc, &leak(system));
    let expected = [
        ("Git.Git", ProgramOutcome::Failed),
        ("Bad.App", ProgramOutcome::Cancelled),
        ("Mozilla.Firefox", ProgramOutcome::NotTried),
    ];
    assert_eq!(results(&report), expected);
    assert_eq!(report.status, RestoreStatus::Cancelled);
    assert_eq!(report.steps.programs, StepStatus::Cancelled);
    // The failure before is in the report too.
    assert_eq!(codes(&report), [Code::ProgramInstallFailed]);
    let reasons = reasons(&report, PROGRAMS);
    assert!(reasons.contains(&Code::Cancelled), "{reasons:?}");
}

#[test]
fn every_program_tells_its_stages() {
    let pc = pc(&PACKAGES[..2]);
    let system = leak(FakeSystem::installed(&["git.git"]));
    let mut runner = Runner::new(&pc);
    runner.system = &system;
    runner.run_steps(&pc.open(), &plan_of(&pc), only(PROGRAMS));
    let stages: Vec<_> = runner
        .events()
        .into_iter()
        .filter_map(|event| match event {
            Event::ProgramInstall { id, stage } => Some((id, stage)),
            _ => None,
        })
        .collect();
    let bad = |stage| ("Bad.App".to_owned(), stage);
    let expected = [
        ("Git.Git".to_owned(), InstallStage::AlreadyInstalled),
        bad(InstallStage::Started),
        bad(InstallStage::Found),
        bad(InstallStage::Installed),
    ];
    assert_eq!(stages, expected);
}
