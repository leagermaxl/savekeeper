//! What a restore does with the values.

use super::*;

#[test]
fn values_are_merged_and_the_old_ones_saved_before() {
    let pc = pc("\"a\"=\"new\"\r\n\"b\"=dword:00000001");
    let mut registry = FakeReg::new("\"a\"=\"old\"\r\n\"mine\"=\"x\"");
    // Only what the import may replace.
    let (dir, expected) = (data_dir(&pc), parsed("\"a\"=\"old\""));
    registry.before = Box::new(move |file| {
        // The file and the journal are complete before the import.
        let id = file.ancestors().nth(2).unwrap().file_name().unwrap();
        let id = id.to_string_lossy().parse().unwrap();
        let log = RestoreLog::read(&dir, id).unwrap();
        let [record] = &log.records[..] else { panic!() };
        assert_eq!(record.status, JournalStatus::Pending);
        assert_eq!(record.action, JournalAction::ImportRegistry);
        let saved = dir.join(record.backup_copy.as_ref().unwrap());
        let saved = RegFile::parse(&fs::read(saved).unwrap(), SCOPE).unwrap();
        assert_eq!(saved, expected);
    });
    let report = restore(&pc, &registry);
    assert_eq!(counts(&report), [1, 0, 0, 0]);
    assert_eq!(report.steps.registry, StepStatus::Done);
    assert_eq!(report.status, RestoreStatus::Finished);
    assert_eq!(report.not_restored, []);
    let expected = parsed("\"a\"=\"new\"\r\n\"b\"=dword:00000001\r\n\"mine\"=\"x\"");
    assert_eq!(registry.now(), expected);
    let log = log(&pc, &report);
    assert_eq!(log.records[0].status, JournalStatus::Done);
    let target = log.records[0].target.to_str().unwrap();
    assert_eq!(target, format!(r"HKEY_CURRENT_USER\{KEY}"));
    assert_eq!(log.report, report);

    // The same again: nothing to do.
    registry.before = Box::new(|_| ());
    let report = restore(&pc, &registry);
    assert_eq!(counts(&report), [0, 1, 0, 0]);
    assert_eq!(registry.imports(), 1);
}

#[test]
fn a_missing_key_is_recorded_as_such() {
    let pc = pc("\"a\"=\"new\"");
    let registry = FakeReg::with(RegFile::default());
    let report = restore(&pc, &registry);
    assert_eq!(counts(&report), [1, 0, 0, 0]);
    let record = &log(&pc, &report).records[0];
    assert_eq!(record.backup_copy, None);
    assert_eq!(registry.now(), parsed("\"a\"=\"new\""));
}

/// What the plan says is what the restore does.
#[test]
fn hostile_files_are_never_imported() {
    let policies = r"Software\Policies\X";
    let own = file("\"a\"=\"b\"");
    let foreign = file("\r\n[HKEY_LOCAL_MACHINE\\X]\r\n\"a\"=\"b\"");
    let deletes = file("\r\n[-HKEY_CURRENT_USER\\Software]");
    let link = file("\"SymbolicLinkValue\"=hex(6):41,00");
    let blocked = |reason| PlanStatus::Blocked { reason };
    // Hive and key of the finding, its file, the status in the plan, the code of the restore.
    for (hive, key, content, status, code) in [
        (
            "hklm",
            KEY,
            &own,
            blocked(BlockReason::ForeignHive),
            Code::ForeignHive,
        ),
        (
            "hkcu",
            KEY,
            &foreign,
            blocked(BlockReason::ForeignHive),
            Code::ForeignHive,
        ),
        (
            "hkcu",
            "",
            &own,
            blocked(BlockReason::ProtectedLocation),
            Code::ProtectedLocation,
        ),
        (
            "hkcu",
            policies,
            &own,
            blocked(BlockReason::ProtectedLocation),
            Code::ProtectedLocation,
        ),
        (
            "hkcu",
            "a\nb",
            &own,
            blocked(BlockReason::InvalidPath),
            Code::InvalidPath,
        ),
        (
            "hkcu",
            r"Software\Other",
            &own,
            PlanStatus::Corrupted,
            Code::Corrupted,
        ),
        (
            "hkcu",
            KEY,
            &deletes,
            PlanStatus::Corrupted,
            Code::Corrupted,
        ),
        ("hkcu", KEY, &link, PlanStatus::Corrupted, Code::Corrupted),
    ] {
        let mut pc = Pc::new();
        pc.manifest["findings"] = json!([]);
        save(&mut pc, ID, hive, key, content);
        let plan = pc.plan(ConflictStrategy::Skip);
        assert_eq!(plan.findings[0].status, status, "{key}");
        let registry = FakeReg::new("\"a\"=\"old\"");
        let before = registry.now();
        let report = restore(&pc, &registry);
        assert_eq!(not_restored(&report), [(id(ID), code, 0)], "{key}");
        let keys = counts(&report);
        assert_eq!((keys[0], keys[1], keys[2] + keys[3]), (0, 0, 1), "{key}");
        assert_eq!(registry.imports(), 0);
        assert_eq!(registry.now(), before);
    }
}

/// The content may change between the plan and the restore, or be another one than the manifest
/// says.
#[test]
fn the_content_has_the_hash_of_the_manifest() {
    let pc = pc("\"a\"=\"new\"");
    let path = pc.backup().join("registry").join(format!("{ID}.reg"));
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &Default::default()).unwrap();
    assert_eq!(plan.findings[0].status, PlanStatus::Ready);
    fs::write(&path, file("\"a\"=\"bad\"")).unwrap();
    let registry = FakeReg::new("\"a\"=\"old\"");
    let mut runner = Runner::new(&pc);
    runner.registry = &registry;
    let report = runner.run_steps(&backup, &plan, STEPS);
    assert_eq!(report.errors[0].code, Code::Corrupted);
    fs::rename(&path, pc.dir.path().join("moved")).unwrap();
    let report = runner.run_steps(&backup, &plan, STEPS);
    assert_eq!(report.errors[0].code, Code::MissingInArchive);
    assert_eq!(registry.imports(), 0);
}

#[test]
fn the_plan_shows_the_key() {
    let mut pc = pc("\"a\"=\"b\"");
    let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let text =
        format!("Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\{run}]\r\n");
    save(
        &mut pc,
        OTHER,
        "hkcu",
        run,
        &crate::reg_file::tests::utf16(&text),
    );
    let plan = pc.plan(ConflictStrategy::Skip);
    let key = plan.findings[0].registry.clone().unwrap();
    assert_eq!(key.key, format!(r"HKCU\{KEY}"));
    assert!(!key.exists);
    let starts = crate::plan::PlanWarning::StartsPrograms {
        findings: vec![id(OTHER)],
    };
    assert!(plan.warnings.contains(&starts), "{:?}", plan.warnings);
}
