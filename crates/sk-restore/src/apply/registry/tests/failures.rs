//! What keeps a key from being restored.

use std::cell::Cell;

use super::*;

fn single_failure(pc: &Pc, registry: &FakeReg) -> (Code, RestoreReport) {
    let report = restore(pc, registry);
    assert_eq!(counts(&report), [0, 0, 1, 0]);
    assert_eq!(report.steps.registry, StepStatus::Done);
    let [issue] = &report.errors[..] else {
        panic!()
    };
    assert_eq!(issue.target, Some(format!(r"HKCU\{KEY}")));
    assert_eq!(not_restored(&report), [(id(ID), issue.code, 0)]);
    (issue.code, report)
}

#[test]
fn a_key_that_cannot_be_saved_is_not_written() {
    let pc = pc("\"a\"=\"new\"");
    for (error, expected) in [
        (ErrorKind::PermissionDenied, Code::AccessDenied),
        (ErrorKind::Other, Code::BackupCopyFailed),
    ] {
        let mut registry = FakeReg::new("\"a\"=\"old\"");
        registry.unreadable = Some(error);
        let (code, _) = single_failure(&pc, &registry);
        assert_eq!(code, expected);
        assert_eq!(registry.imports(), 0);
    }
    // The rollback would refuse the file with these values.
    let registry = FakeReg::with(parsed("\"a\"=\"old\"").with_links());
    let (code, _) = single_failure(&pc, &registry);
    assert_eq!(code, Code::BackupCopyFailed);
    assert_eq!(registry.imports(), 0);
}

/// `reg.exe` reports a success but has not set everything.
#[test]
fn an_import_is_checked() {
    let pc = pc("\"a\"=\"new\"\r\n\"b\"=\"new\"");
    let mut registry = FakeReg::new("\"a\"=\"old\"");
    registry.dropped = Some("b");
    let (code, report) = single_failure(&pc, &registry);
    assert_eq!(code, Code::RegistryImportFailed);
    // `a` is set, so the rollback has to look.
    assert_eq!(log(&pc, &report).records[0].status, JournalStatus::Pending);
}

#[test]
fn errors_of_reg_exe_have_codes() {
    let failed = || ExportError::ProcessFailed {
        code: 1,
        stderr: String::new(),
    };
    let missing = || ExportError::Io(ErrorKind::NotFound.into());
    let broken_pipe = || ExportError::Io(ErrorKind::BrokenPipe.into());
    let (yes, no) = (JournalStatus::Failed, JournalStatus::Pending);
    for (mode, code, status) in [
        (
            Mode::Refuses(|| ExportError::NotAvailable),
            Code::RegistryDisabled,
            yes,
        ),
        (Mode::Refuses(missing), Code::RegistryToolMissing, yes),
        (Mode::Fails(failed), Code::RegistryImportFailed, no),
        (Mode::Fails(broken_pipe), Code::RegistryImportFailed, no),
        (
            Mode::Fails(|| ExportError::Timeout),
            Code::RegistryTimeout,
            no,
        ),
    ] {
        let pc = pc("\"a\"=\"new\"\r\n\"b\"=\"new\"");
        let registry = FakeReg::new("\"a\"=\"old\"");
        registry.mode(mode);
        let (found, report) = single_failure(&pc, &registry);
        assert_eq!(found, code);
        // A half of the values may be set, so the rollback has to look.
        assert_eq!(log(&pc, &report).records[0].status, status);
    }
}

#[test]
fn a_running_program_keeps_its_keys() {
    let mut pc = pc("\"a\"=\"new\"");
    pc.manifest["findings"][0]["app"] = json!({
        "id": "game", "kind": "game", "name": "Game", "source_ids": {},
        "process_names": ["Game.exe"]
    });
    pc.env.running_processes = ["GAME.EXE".to_owned()].into_iter().collect();
    let registry = FakeReg::new("");
    let (code, report) = single_failure(&pc, &registry);
    assert_eq!(code, Code::AppRunning);
    assert_eq!(report.not_restored[0].processes, ["game.exe"]);
    assert_eq!(registry.imports(), 0);
}

fn two_keys() -> Pc {
    let mut pc = pc("\"a\"=\"new\"");
    save(&mut pc, OTHER, "hkcu", KEY, &file("\"b\"=\"new\""));
    pc
}

#[test]
fn a_stop_leaves_the_rest_as_it_is() {
    // Before the first key, and after its import has begun.
    for during in [false, true] {
        let pc = two_keys();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &Default::default()).unwrap();
        let mut registry = FakeReg::new("\"a\"=\"old\"");
        let mut runner = Runner::new(&pc);
        match during {
            false => runner.cancel.cancel(),
            true => {
                let cancel = runner.cancel.clone();
                registry.before = Box::new(move |_| cancel.cancel());
            }
        }
        runner.registry = &registry;
        let report = runner.run_steps(&backup, &plan, STEPS);
        assert_eq!(report.status, RestoreStatus::Cancelled);
        assert_eq!(report.steps.registry, StepStatus::Cancelled);
        let imported = u64::from(during);
        assert_eq!(counts(&report), [imported, 0, 0, 2 - imported]);
        assert_eq!(registry.imports() as u64, imported);
        assert_eq!(not_restored(&report).len() as u64, 2 - imported);
    }
}

/// A killed import may have set some values.
#[test]
fn a_killed_import_can_be_undone() {
    let pc = two_keys();
    let registry = FakeReg::new("\"a\"=\"old\"");
    registry.mode(Mode::Fails(|| ExportError::Cancelled));
    let report = restore(&pc, &registry);
    assert_eq!(report.status, RestoreStatus::Cancelled);
    assert_eq!(counts(&report), [0, 0, 1, 1]);
    assert_eq!(log(&pc, &report).records[0].status, JournalStatus::Pending);
}

#[test]
fn without_a_journal_nothing_is_imported() {
    for (lines, imports, expected) in [(0, 0, [0, 0, 0, 2]), (1, 1, [1, 0, 0, 1])] {
        let pc = two_keys();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &Default::default()).unwrap();
        let registry = FakeReg::new("\"a\"=\"old\"");
        let mut runner = Runner::new(&pc);
        runner.registry = &registry;
        runner.journal_lines = lines;
        let report = runner.run_steps(&backup, &plan, STEPS);
        assert_eq!(report.status, RestoreStatus::Interrupted);
        assert_eq!(report.steps.registry, StepStatus::Failed);
        assert_eq!(registry.imports(), imports);
        assert_eq!(counts(&report), expected);
    }
}

/// The files come first, and a stop there is one for the registry too.
#[test]
fn a_stop_in_the_files_is_one_for_the_keys() {
    let mut pc = pc("\"a\"=\"new\"");
    pc.finding(OTHER, r"{DOCUMENTS}\Game");
    pc.save(OTHER, "a.txt", "saved");
    save(&mut pc, "aa", "hklm", KEY, &file(""));
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &Default::default()).unwrap();
    let steps = ApplySteps {
        files: true,
        ..STEPS
    };
    let registry = FakeReg::new("\"a\"=\"old\"");
    let mut runner = Runner::new(&pc);
    runner.registry = &registry;
    let moves = Cell::new(0);
    let fail = |_: &Path, _: &Path| {
        moves.set(moves.get() + 1);
        assert_eq!(registry.imports(), 0);
        Ok(())
    };
    runner.before_move = &fail;
    let report = runner.run_steps(&backup, &plan, steps);
    assert_eq!((moves.get(), registry.imports()), (1, 1));
    assert_eq!(not_restored(&report), [(id("aa"), Code::ForeignHive, 0)]);

    runner.cancel.cancel();
    let report = runner.run_steps(&backup, &plan, steps);
    assert_eq!(report.steps.files, StepStatus::Cancelled);
    assert_eq!(report.steps.registry, StepStatus::NotRun);
    assert_eq!(counts(&report), [0, 0, 0, 2]);
    let expected = [
        (id(ID), Code::Cancelled, 0),
        (id(OTHER), Code::Cancelled, 1),
        (id("aa"), Code::ForeignHive, 0),
    ];
    assert_eq!(not_restored(&report), expected);
    assert_eq!(registry.imports(), 1);
}
