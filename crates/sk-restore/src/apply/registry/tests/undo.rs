//! The rollback.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::super::rollback::{rollback_with, RegistryRollbackReport, Tools};
use super::*;
use crate::apply::rollback::marks::open_file;
use crate::apply::RollbackStatus as Status;

fn try_undo(
    pc: &Pc,
    log: &RestoreLog,
    registry: &FakeReg,
    cancel: &CancellationToken,
) -> Result<RegistryRollbackReport, RestoreError> {
    let (events, _): (EventSink, _) = unbounded_channel();
    let ctx = RestoreContext {
        env: &pc.env,
        data_dir: &data_dir(pc),
        elevation: &MockBroker::new(),
        retry_locked: Default::default(),
        events,
        cancel: cancel.clone(),
    };
    let tools = Tools {
        access: registry,
        open_marks: &open_file,
        sync: &|_| Ok(()),
    };
    rollback_with(log, &ctx, &tools)
}

fn undo(pc: &Pc, log: &RestoreLog, registry: &FakeReg) -> RegistryRollbackReport {
    try_undo(pc, log, registry, &CancellationToken::new()).unwrap()
}

/// Restores `a` and `new`, and returns the journal.
fn restored(pc: &Pc, registry: &FakeReg) -> RestoreLog {
    log(pc, &restore(pc, registry))
}

const SAVED: &str = "\"a\"=\"restored\"\r\n\"b\"=\"restored\"\r\n\"new\"=\"n\"";
const OLD: &str = "\"a\"=\"old\"\r\n\"b\"=hex(2):25,00,00,00\r\n\"other\"=\"x\"";

#[test]
fn old_values_return_and_new_ones_stay() {
    let pc = pc(SAVED);
    let registry = FakeReg::new(OLD);
    let log = restored(&pc, &registry);
    let result = undo(&pc, &log, &registry);
    let expected = RegistryRollbackReport {
        status: Status::Finished,
        restored: 1,
        kept_changed: vec![],
        has_new: true,
        failed: 0,
        errors: vec![],
    };
    assert_eq!(result, expected);
    let values = parsed(&format!("{OLD}\r\n\"new\"=\"n\""));
    assert_eq!(registry.now(), values);

    // A later restore is not undone by the rollback of an earlier one.
    let _ = restored(&pc, &registry);
    let imports = registry.imports();
    assert_eq!(undo(&pc, &log, &registry), expected);
    assert_eq!(registry.imports(), imports);
    let report = RestoreLog::read(&data_dir(&pc), log.report.restore_id).unwrap();
    let summary = report.report.registry_rollback.unwrap();
    assert_eq!((summary.status, summary.restored), (Status::Finished, 1));
    assert_eq!(report.report.rollback, None);
}

#[test]
fn a_changed_value_stays() {
    let pc = pc(SAVED);
    let registry = FakeReg::new(OLD);
    let log = restored(&pc, &registry);
    registry.set("\"a\"=\"mine\"");
    let result = undo(&pc, &log, &registry);
    assert_eq!(result.status, Status::Finished);
    assert_eq!(result.kept_changed, [format!(r"HKCU\{KEY}")]);
    let expected =
        parsed("\"a\"=\"mine\"\r\n\"b\"=hex(2):25,00,00,00\r\n\"other\"=\"x\"\r\n\"new\"=\"n\"");
    assert_eq!(registry.now(), expected);
    let again = undo(&pc, &log, &registry);
    assert_eq!(again, result);
}

/// The first call says which keys below the one of the finding it has left; so does the next.
#[test]
fn a_finished_rollback_names_the_same_keys() {
    let sub = |value: &str| format!("\r\n[HKEY_CURRENT_USER\\{KEY}\\sub]\r\n\"b\"=\"{value}\"");
    let pc = pc(&sub("restored"));
    let registry = FakeReg::new(&sub("old"));
    let log = restored(&pc, &registry);
    registry.set(&sub("mine"));
    let result = undo(&pc, &log, &registry);
    assert_eq!(result.kept_changed, [format!(r"HKCU\{KEY}\sub")]);
    assert_eq!(undo(&pc, &log, &registry), result);
}

/// The import of the rollback is complete, but there is no mark for it.
#[test]
fn a_crash_after_the_import_is_counted() {
    let pc = pc("\"a\"=\"restored\"");
    let registry = FakeReg::new("\"a\"=\"old\"");
    let log = restored(&pc, &registry);
    // It sets one value, and there is only one.
    registry.mode(Mode::Crashes);
    assert!(catch_unwind(AssertUnwindSafe(|| undo(&pc, &log, &registry))).is_err());
    assert_eq!(registry.now(), parsed("\"a\"=\"old\""));
    registry.mode(Mode::Works);
    let imports = registry.imports();
    let result = undo(&pc, &log, &registry);
    assert_eq!((result.status, result.restored), (Status::Finished, 1));
    assert_eq!(registry.imports(), imports);
}

/// What cannot be read is not taken for a value that is gone, and a success of `reg.exe` is
/// checked.
#[test]
fn an_undo_without_certainty_is_an_error() {
    let pc = pc(SAVED);
    let mut registry = FakeReg::new(OLD);
    let log = restored(&pc, &registry);
    let imports = registry.imports();
    registry.unreadable = Some(ErrorKind::PermissionDenied);
    let result = undo(&pc, &log, &registry);
    assert_eq!((result.status, result.failed), (Status::Incomplete, 1));
    assert_eq!(result.errors[0].code, Code::AccessDenied);
    assert_eq!(registry.imports(), imports);
    registry.unreadable = None;
    registry.dropped = Some("a");
    let result = undo(&pc, &log, &registry);
    assert_eq!((result.status, result.failed), (Status::Incomplete, 1));
    assert_eq!(result.errors[0].code, Code::RegistryImportFailed);
    registry.dropped = None;
    assert_eq!(undo(&pc, &log, &registry).status, Status::Finished);
    assert!(registry.now().contains(&parsed(OLD)));
}

/// Identifiers that would give the same file names.
#[test]
fn findings_have_their_own_files() {
    for (one, two) in [
        ("a.restored", "a"),
        ("b.old", "b"),
        ("c.undo1", "c"),
        ("1", "2"),
    ] {
        let mut pc = Pc::new();
        pc.manifest["findings"] = json!([]);
        for (n, id) in [one, two].into_iter().enumerate() {
            let content = file(&format!("\"{n}\"=\"new\""));
            save(&mut pc, id, "hkcu", KEY, &content);
        }
        let old = "\"0\"=\"old\"\r\n\"1\"=\"old\"";
        let registry = FakeReg::new(old);
        let report = restore(&pc, &registry);
        assert_eq!(counts(&report), [2, 0, 0, 0], "{one}");
        let result = undo(&pc, &log(&pc, &report), &registry);
        assert_eq!((result.status, result.restored), (Status::Finished, 2));
        assert_eq!(registry.now(), parsed(old), "{one}");
    }
}

#[test]
fn a_new_key_stays() {
    let pc = pc(SAVED);
    let registry = FakeReg::with(RegFile::default());
    let log = restored(&pc, &registry);
    let result = undo(&pc, &log, &registry);
    assert_eq!((result.status, result.restored), (Status::Finished, 0));
    assert!(result.has_new);
    assert_eq!(registry.now(), parsed(SAVED));
}

/// SaveKeeper ends in the middle of the import, and then in the middle of the rollback.
#[test]
fn a_crash_can_be_undone() {
    let pc = pc(SAVED);
    let registry = FakeReg::new(OLD);
    registry.mode(Mode::Crashes);
    assert!(catch_unwind(AssertUnwindSafe(|| restore(&pc, &registry))).is_err());
    let log = log_after_crash(&pc);
    assert_eq!(log.report.status, RestoreStatus::Running);
    assert_eq!(log.records[0].status, JournalStatus::Pending);
    assert!(registry.now() != parsed(OLD));

    registry.now.lock().unwrap().import(&parsed(SAVED), 2);
    assert!(catch_unwind(AssertUnwindSafe(|| undo(&pc, &log, &registry))).is_err());
    registry.mode(Mode::Works);
    let result = undo(&pc, &log, &registry);
    assert_eq!((result.status, result.restored), (Status::Finished, 1));
    assert_eq!(registry.now(), parsed(OLD));
}

/// The connection to `reg.exe` breaks after it has set a value. If there is no `reg.exe`, nothing
/// was changed, and the rollback leaves the key alone.
#[test]
fn an_io_error_of_the_import_can_be_undone() {
    let broken_pipe = || ExportError::Io(ErrorKind::BrokenPipe.into());
    let missing = || ExportError::Io(ErrorKind::NotFound.into());
    for (mode, status, restored) in [
        (Mode::Fails(broken_pipe), JournalStatus::Pending, 1),
        (Mode::Refuses(missing), JournalStatus::Failed, 0),
    ] {
        let pc = pc("\"a\"=\"restored\"\r\n\"b\"=\"restored\"");
        let registry = FakeReg::new(OLD);
        registry.mode(mode);
        let report = restore(&pc, &registry);
        assert_eq!(counts(&report), [0, 0, 1, 0]);
        assert_eq!(registry.now() != parsed(OLD), restored == 1);
        let log = log(&pc, &report);
        assert_eq!(log.records[0].status, status);

        registry.mode(Mode::Works);
        let imports = registry.imports();
        let result = undo(&pc, &log, &registry);
        assert_eq!(result.status, Status::Finished);
        assert_eq!((result.restored, result.has_new), (restored, false));
        assert_eq!(registry.imports() - imports, restored as usize);
        assert_eq!(registry.now(), parsed(OLD));
    }
}

#[test]
fn an_error_or_a_stop_can_be_repeated() {
    let pc = pc(SAVED);
    let registry = FakeReg::new(OLD);
    let log = restored(&pc, &registry);
    let cancel = CancellationToken::new();
    cancel.cancel();
    let result = try_undo(&pc, &log, &registry, &cancel).unwrap();
    assert_eq!(result.status, Status::Cancelled);
    registry.mode(Mode::Fails(|| ExportError::Timeout));
    let result = undo(&pc, &log, &registry);
    assert_eq!((result.status, result.failed), (Status::Incomplete, 1));
    assert_eq!(result.errors[0].code, Code::RegistryTimeout);
    registry.mode(Mode::Works);
    assert_eq!(undo(&pc, &log, &registry).status, Status::Finished);
    assert!(registry.now().contains(&parsed(OLD)));
}

/// Nothing in the data folder leads to another key.
#[test]
fn changed_files_and_records_are_refused() {
    let foreign = file("\r\n[HKEY_LOCAL_MACHINE\\X]\r\n\"a\"=\"b\"");
    let hash = blake3::hash(&foreign).to_hex().to_string();
    let target = |key: &str| Path::new(r"HKEY_CURRENT_USER").join(key);
    type Change<'a> = &'a dyn Fn(&mut JournalRecord, &Path);
    let changes: [(Change<'_>, Code); 7] = [
        (
            &|_, old| fs::write(old, &foreign).unwrap(),
            Code::JournalFailed,
        ),
        // Also if the hash is right.
        (
            &|record, old| {
                fs::write(old, &foreign).unwrap();
                record.backup_blake3 = Some(hash.clone());
            },
            Code::JournalFailed,
        ),
        (
            &|record, _| record.backup_blake3 = None,
            Code::JournalFailed,
        ),
        (
            &|_, old| fs::rename(old, old.with_extension("x")).unwrap(),
            Code::OldFileMissing,
        ),
        (
            &|record, _| record.target = target(r"Software\Other"),
            Code::JournalFailed,
        ),
        (
            &|record, _| record.target = target(r"Software\Policies"),
            Code::JournalFailed,
        ),
        (
            &|record, _| record.target = r"HKEY_LOCAL_MACHINE\Software\X".into(),
            Code::JournalFailed,
        ),
    ];
    for (n, (change, code)) in changes.into_iter().enumerate() {
        let pc = pc(SAVED);
        let registry = FakeReg::new(OLD);
        let mut log = restored(&pc, &registry);
        let (before, imports) = (registry.now(), registry.imports());
        let old = data_dir(&pc).join(log.records[0].backup_copy.as_ref().unwrap());
        change(&mut log.records[0], &old);
        let result = undo(&pc, &log, &registry);
        assert_eq!(result.status, Status::Incomplete, "{n}");
        assert_eq!(result.errors[0].code, code, "{n}");
        assert_eq!((registry.now(), registry.imports()), (before, imports));
    }
}

#[test]
fn a_restore_of_somebody_else_is_not_undone() {
    let mut pc = pc(SAVED);
    let registry = FakeReg::new(OLD);
    let log = restored(&pc, &registry);
    pc.env.machine_name = "OTHER".to_owned();
    pc.env.user_name = "other".to_owned();
    let mut log = log;
    log.report.owner = None;
    let result = try_undo(&pc, &log, &registry, &CancellationToken::new());
    assert!(matches!(result, Err(RestoreError::OtherComputer)));
    assert_eq!(registry.imports(), 1);
}
