//! The program ends at any moment of a restore or of a rollback (SPEC-13 §5).

use super::super::super::journal::Lines;
use super::*;

/// Where a restore crashes.
#[derive(Debug, Clone, Copy)]
enum At {
    /// At this line of the journal, before (`false`) or after it is written.
    Line(usize, bool),
    /// Before this move.
    Move(usize),
}

/// Restores until the crash, puts back the temporary file, which only
/// a panic removes, and undoes the rest.
fn check_restore_crash(when: At) {
    for has_temp in [None, Some("sa"), Some("whole")] {
        let pc = mixed();
        let before = state(&pc);
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let mut runner = Runner::new(&pc);
        let moves = Cell::new(0);
        let crash = |_: &Path, _: &Path| match when {
            At::Move(at) if moves.replace(moves.get() + 1) == at => panic!("crash"),
            _ => Ok(()),
        };
        runner.before_move = &crash;
        if let At::Line(line, is_written) = when {
            runner.journal_lines = line;
            runner.journal_crash = Some(is_written);
        }
        let ended = catch_unwind(AssertUnwindSafe(|| runner.run(&backup, &plan)));
        assert!(ended.is_err(), "{when:?}");
        let log = only_log(&pc);
        let last = log.records.last();
        let temp = last.filter(|r| r.status == JournalStatus::Pending);
        let temp = temp.and_then(|r| Some((r, r.temp.clone()?)));
        if temp.is_none() && has_temp.is_some() {
            // The same as before.
            return;
        }
        if let (Some(content), Some((record, temp))) = (has_temp, temp) {
            // After the last move there is none.
            let is_moved = fs::read(&record.target)
                .is_ok_and(|c| Some(blake3::hash(&c).to_hex().to_string()) == record.blake3);
            if !is_moved {
                let whole = record.entry.clone().unwrap();
                let whole = read(pc.backup().join(whole));
                let content = if content == "whole" { &whole } else { content };
                fs::write(temp, content).unwrap();
            }
        }
        let result = Undo::new(&pc).run(&log);
        assert_eq!(
            result.status,
            RollbackStatus::Finished,
            "{when:?} {result:?}"
        );
        assert_eq!(result.kept_changed, [] as [PathBuf; 0], "{when:?}");
        assert_eq!(state(&pc), before, "{when:?}");
        check_no_temp_files(&pc);
        // Its report is still `running`: only the rollback is finished.
        let report = only_log(&pc).report;
        assert_eq!(report.status, super::super::super::RestoreStatus::Running);
        assert!(report.rollback.is_some());
    }
}

/// The log of the only restore.
fn only_log(pc: &Pc) -> RestoreLog {
    let found = fs::read_dir(data_dir(pc).join(RESTORES)).unwrap();
    let mut ids = found.filter_map(|item| {
        let path = item.unwrap().path();
        let is_report = path.extension().is_some_and(|e| e == "json");
        is_report.then(|| path.file_stem().unwrap().to_str().unwrap().parse().unwrap())
    });
    RestoreLog::read(&data_dir(pc), ids.next().unwrap()).unwrap()
}

/// The journal ends at any line; what the next line announces has not happened yet, or it has
/// just been written.
#[test]
fn a_restore_that_ended_at_any_line_is_undone() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let journal = read(data_dir(&pc).join(&report.journal_path));
    let lines = journal.lines().count();
    assert!(lines > 10);
    for line in 0..lines {
        for is_written in [false, true] {
            check_restore_crash(At::Line(line, is_written));
        }
    }
}

#[test]
fn a_restore_that_ended_before_any_move_is_undone() {
    for crash_at in 0..6 {
        check_restore_crash(At::Move(crash_at));
    }
}

/// The steps of a rollback of [`mixed`]: marks, deletions and moves, before and after each.
#[test]
fn a_rollback_that_ended_at_any_step_goes_on() {
    struct CrashingLines(Box<dyn Lines>, fn());
    impl Lines for CrashingLines {
        fn write(&mut self, line: &[u8]) -> io::Result<()> {
            (self.1)();
            self.0.write(line)?;
            (self.1)();
            Ok(())
        }
        fn sync(&self) -> io::Result<()> {
            self.0.sync()
        }
    }

    static STEPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static CRASH_AT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    use std::sync::atomic::Ordering::Relaxed;
    fn step() {
        if STEPS.fetch_add(1, Relaxed) == CRASH_AT.load(Relaxed) {
            panic!("crash");
        }
    }

    let mut crashes = 0;
    loop {
        STEPS.store(0, Relaxed);
        CRASH_AT.store(crashes, Relaxed);
        let pc = mixed();
        let before = state(&pc);
        let mut own = contents(&pc);
        own.sort();
        let report = restore(&pc, S::Overwrite);
        let hook = |_: bool, _: &Path| {
            step();
            Ok(())
        };
        let mut undo_ = Undo::new(&pc);
        undo_.on_move = &hook;
        undo_.on_remove = &hook;
        undo_.open_marks = &|path| Ok(Box::new(CrashingLines(marks::open_file(path)?, step)));
        let log_ = log(&pc, &report);
        let ended = catch_unwind(AssertUnwindSafe(|| undo_.run(&log_)));
        if ended.is_ok() {
            break;
        }
        // Nothing of the user is lost, and it is known that the rollback has begun.
        let now = contents(&pc);
        assert!(own.iter().all(|content| now.contains(content)), "{crashes}");
        let summary = log(&pc, &report).report.rollback.unwrap();
        assert_eq!(summary.status, RollbackStatus::Running);
        let result = undo(&pc, &report);
        assert_eq!(result.status, RollbackStatus::Finished, "{result:?}");
        assert_eq!((result.kept_changed.len(), result.failed), (0, 0));
        assert_eq!(result.restored, 2, "{crashes}");
        let looks = |state: Vec<String>| match cfg!(windows) {
            // A crash right after a move leaves the creation time of the file that had the
            // name before.
            true => state.into_iter().map(without_created).collect(),
            false => state,
        };
        assert_eq!(looks(state(&pc)), looks(before), "{crashes}");
        crashes += 1;
    }
    assert!(crashes > 25, "{crashes}");
}

/// Without the creation time, the last part of a line.
fn without_created(line: String) -> String {
    match line.rfind(", Some(") {
        Some(end) => line[..end].to_owned(),
        None => line,
    }
}

/// Moves that fail now or always, and deletions that fail.
#[test]
fn an_error_loses_nothing_and_can_be_repeated() {
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    let restored = state(&pc);
    let no = |is_done: bool, _: &Path| match is_done {
        true => Ok(()),
        false => Err(io::Error::other("no")),
    };
    let mut undo_ = Undo::new(&pc);
    undo_.on_remove = &no;
    let result = undo_.run(&log(&pc, &report));
    // Four files, and the only folder that is empty.
    assert_eq!(result.status, RollbackStatus::Incomplete);
    assert_eq!(numbers(&result), [0, 0, 0, 5]);
    assert!(result.errors.iter().all(|e| e.code == Code::Io));
    assert_eq!(state(&pc), restored);

    let mut undo_ = Undo::new(&pc);
    undo_.on_move = &no;
    let result = undo_.run(&log(&pc, &report));
    assert_eq!(numbers(&result), [0, 2, 0, 2]);
    for error in &result.errors {
        assert_eq!(error.code, Code::OldFileMoved);
        assert!(error.message.contains("the old file is"), "{error:?}");
    }
    let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
    assert_eq!(read(copy), "mine");

    let result = undo(&pc, &report);
    assert_eq!(result.status, RollbackStatus::Finished);
    assert_eq!(numbers(&result), ALL_UNDONE);
    assert_eq!(state(&pc), before);
}

/// The disk of the data folder is full: the files are undone all the same.
#[test]
fn marks_that_cannot_be_written_stop_nothing() {
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    let mut undo_ = Undo::new(&pc);
    undo_.open_marks = &|_| Err(io::ErrorKind::StorageFull.into());
    let result = undo_.run(&log(&pc, &report));
    assert_eq!(result.status, RollbackStatus::Finished);
    assert_eq!(numbers(&result), ALL_UNDONE);
    assert_eq!(state(&pc), before);
}

/// The report cannot be written: the caller is told that nobody will know of the rollback.
#[test]
fn a_report_that_cannot_be_written_is_an_error() {
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    let log = log(&pc, &report);
    let temp = data_dir(&pc).join(RESTORES);
    fs::create_dir(temp.join(format!("{}.json.tmp", report.restore_id))).unwrap();
    let result = Undo::new(&pc).run(&log);
    assert_eq!(result.status, RollbackStatus::Incomplete);
    assert_eq!(result.errors[0].code, Code::JournalFailed);
    assert_eq!(numbers(&result), ALL_UNDONE);
    assert_eq!(state(&pc), before);
    assert_eq!(numbers(&Undo::new(&pc).run(&log)), ALL_UNDONE);
}
