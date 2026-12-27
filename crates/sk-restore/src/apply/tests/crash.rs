//! The old file is never lost: it is at its place, or the journal knows where (SPEC-13 §4.3).

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::*;

fn two_files() -> Pc {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, "sub/b.txt", "saved too");
    pc.put("a.txt", "mine", Duration::ZERO);
    pc.put("sub/b.txt", "mine too", Duration::ZERO);
    pc
}

fn check(pc: &Pc, log: &RestoreLog, when: &str) {
    assert!(is_findable(pc, "a.txt", "mine", log), "{when}: {log:#?}");
    assert!(is_findable(pc, "sub/b.txt", "mine too", log), "{when}");
}

/// The program ends before every possible move.
#[test]
fn a_crash_loses_nothing() {
    for crash_at in 0..4 {
        let pc = two_files();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let moves = Cell::new(0);
        let crash = |_: &Path, _: &Path| {
            // The journal is complete before the move.
            check(&pc, &log_after_crash(&pc), "before a move");
            if moves.replace(moves.get() + 1) == crash_at {
                panic!("crash");
            }
            Ok(())
        };
        let mut runner = Runner::new(&pc);
        runner.before_move = &crash;
        let ended = catch_unwind(AssertUnwindSafe(|| runner.run(&backup, &plan)));
        assert!(ended.is_err());
        let log = log_after_crash(&pc);
        assert_eq!(log.report.status, RestoreStatus::Running);
        assert_eq!(log.report.finished_at, None);
        check(&pc, &log, "after a crash");
        // Everything that may be half done has a record.
        let pending = log
            .records
            .iter()
            .filter(|r| r.status == JournalStatus::Pending);
        let pending: Vec<_> = pending.collect();
        assert_eq!(pending.len(), 1);
        assert!(pending[0].temp.is_some() && pending[0].backup_copy.is_some());
    }
}

/// A move fails, now and at every later attempt.
#[test]
fn a_failed_move_loses_nothing() {
    for (fail_from, fail_to) in [(0, 9), (1, 1), (1, 9)] {
        let pc = two_files();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let moves = Cell::new(0);
        let fail = |_: &Path, _: &Path| {
            let now = moves.replace(moves.get() + 1);
            if (fail_from..=fail_to).contains(&now) {
                return Err(io::Error::other("no"));
            }
            Ok(())
        };
        let mut runner = Runner::new(&pc);
        runner.before_move = &fail;
        let report = runner.run(&backup, &plan);
        check_no_temp_files(&pc);
        let log = log(&pc, &report);
        check(&pc, &log, "after an error");
        match (fail_from, fail_to) {
            (0, _) => {
                assert_eq!(codes(&report), [Code::BackupCopyFailed; 2]);
                assert_eq!(read(pc.at("a.txt")), "mine");
            }
            // The old file is back.
            (_, 1) => {
                assert_eq!(counts(&report), [0, 1, 0, 0, 0, 1]);
                assert_eq!(codes(&report), [Code::Io]);
                assert_eq!(read(pc.at("a.txt")), "mine");
                assert_eq!(log.records[0].status, JournalStatus::Failed);
            }
            _ => {
                assert_eq!(codes(&report)[0], Code::OldFileMoved);
                assert!(!pc.at("a.txt").exists());
                assert_eq!(log.records[0].status, JournalStatus::Pending);
            }
        }
    }
}

/// The disk of the journal is full after any number of lines.
#[test]
fn without_a_journal_nothing_is_replaced() {
    for journal_lines in 0..6 {
        let pc = two_files();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let mut runner = Runner::new(&pc);
        runner.journal_lines = journal_lines;
        let report = runner.run(&backup, &plan);
        check_no_temp_files(&pc);
        assert_eq!(report.status, RestoreStatus::Interrupted);
        assert_eq!(report.steps.files, StepStatus::Failed);
        let error = report.interrupted_by.clone().unwrap();
        assert_eq!(error.code, Code::JournalFailed);
        check(&pc, &log(&pc, &report), "with a short journal");
        // A file needs three lines: its start, the place of the old file, its end.
        let replaced = (journal_lines + 1) / 3;
        assert_eq!(report.files.overwritten, replaced as u64);
        if replaced == 0 {
            assert_eq!(read(pc.at("a.txt")), "mine");
        }
    }
}

/// After a journal that failed the report has the files that are missing.
#[test]
fn a_failed_journal_leaves_no_file_out() {
    for (journal_lines, missing) in [(0, 2), (1, 2), (2, 1), (3, 1), (5, 0)] {
        let pc = two_files();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let mut runner = Runner::new(&pc);
        runner.journal_lines = journal_lines;
        let report = runner.run(&backup, &plan);
        let files: u64 = not_restored(&report).iter().map(|(.., files)| files).sum();
        assert_eq!(files, missing, "{journal_lines}");
    }
}

/// The last line may be half written.
#[test]
fn a_torn_line_is_ignored() {
    let pc = two_files();
    let report = restore(&pc, S::Overwrite);
    let path = data_dir(&pc).join(&report.journal_path);
    let whole = log(&pc, &report);
    let mut bytes = fs::read(&path).unwrap();
    bytes.extend_from_slice(br#"{"n":9,"action":"crea"#);
    fs::write(&path, &bytes).unwrap();
    assert_eq!(log(&pc, &report), whole);
    bytes.extend_from_slice(b"\n");
    fs::write(&path, &bytes).unwrap();
    let damaged = RestoreLog::read(&data_dir(&pc), report.restore_id);
    assert!(matches!(damaged, Err(RestoreError::Journal { .. })));
}
