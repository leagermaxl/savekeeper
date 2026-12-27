#![allow(clippy::unwrap_used)]

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};

use sk_backup::RetryPolicy;
use sk_core::win::elevation::MockBroker;
use sk_core::CancellationToken;
use time::Duration;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::super::old_files::OLD_FILES;
use super::super::tests::{
    check_no_temp_files, counts, data_dir, log, options, read, restore, Runner,
};
use super::*;
use crate::plan::tests::{link_folder, Pc, ID};
use crate::plan::ConflictStrategy as S;
use RestoreErrorCode as Code;

mod crash;
mod journal;
mod places;
mod results;
#[cfg(windows)]
mod windows;

/// Rolls a restore back, with hooks. They are called before (`false`) and after (`true`) every
/// step; an error before it is its result.
struct Undo<'a> {
    pc: &'a Pc,
    cancel: CancellationToken,
    on_move: &'a dyn Fn(bool, &Path) -> io::Result<()>,
    on_remove: &'a dyn Fn(bool, &Path) -> io::Result<()>,
    open_marks: OpenLines<'a>,
    /// Restored files are deleted as on a file system that frees the name only when the last
    /// reader has closed the file. It happens at the next step, when the rollback has closed it.
    is_plain: bool,
    events: RefCell<Option<UnboundedReceiver<Event>>>,
}

impl<'a> Undo<'a> {
    fn new(pc: &'a Pc) -> Self {
        Self {
            pc,
            cancel: CancellationToken::new(),
            on_move: &|_, _| Ok(()),
            on_remove: &|_, _| Ok(()),
            open_marks: &marks::open_file,
            is_plain: false,
            events: RefCell::default(),
        }
    }

    fn try_run(&self, log: &RestoreLog) -> Result<RollbackReport, RestoreError> {
        let (events, receiver) = unbounded_channel();
        *self.events.borrow_mut() = Some(receiver);
        let ctx = RestoreContext {
            env: &self.pc.env,
            data_dir: &data_dir(self.pc),
            elevation: &MockBroker::new(),
            retry_locked: RetryPolicy {
                attempts: 2,
                delays_ms: vec![1],
            },
            events,
            cancel: self.cancel.clone(),
        };
        let going = Cell::new(None);
        let free_name = || {
            if let Some(path) = going.take() {
                delete_on_close(path);
            }
        };
        let tools = Tools {
            rename: &|from, to| {
                free_name();
                (self.on_move)(false, to)?;
                sk_core::fs::rename_new(from, to)?;
                (self.on_move)(true, to)
            },
            remove: &|file, path| {
                free_name();
                (self.on_remove)(false, path)?;
                match self.is_plain && !path.is_dir() {
                    true => going.set(Some(path.to_path_buf())),
                    false => sk_core::fs::remove_open(file, path)?,
                }
                (self.on_remove)(true, path)
            },
            open_marks: self.open_marks,
            sync: &|_| Ok(()),
        };
        rollback_with(log, &ctx, &tools)
    }

    fn run(&self, log: &RestoreLog) -> RollbackReport {
        self.try_run(log).unwrap()
    }
}

/// Deletes a file; its name is free when nobody reads it any more.
fn delete_on_close(path: PathBuf) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        let mut options = fs::File::options();
        let options = options.access_mode(DELETE).share_mode(7);
        let options = options.custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
        drop(options.open(path).unwrap());
    }
    #[cfg(not(windows))]
    fs::remove_file(path).unwrap();
}

/// Reads the journal anew, as after a start of the program.
fn undo(pc: &Pc, report: &RestoreReport) -> RollbackReport {
    Undo::new(pc).run(&log(pc, report))
}

/// `restored, deleted, kept, failed`.
fn numbers(report: &RollbackReport) -> [u64; 4] {
    let kept = report.kept_changed.len() as u64;
    [report.restored, report.deleted, kept, report.failed]
}

/// Everything on the computer except the folders for old files: names as they are written,
/// contents of files, their times and attributes, and the attributes of folders.
fn state(pc: &Pc) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![pc.dir.path().join("pc")];
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(to_extended(&folder)).unwrap() {
            let item = item.unwrap();
            if item.file_name() == OLD_FILES {
                continue;
            }
            let path = item.path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let look = super::super::moves::attributes(&meta);
            if meta.is_dir() {
                found.push(format!("{path:?} {look:x}"));
                folders.push(path);
            } else {
                let content = fs::read(&path).unwrap();
                let content = String::from_utf8_lossy(&content);
                let times = (meta.modified().ok(), meta.created().ok());
                found.push(format!("{path:?} {look:x} {content:?} {times:?}"));
            }
        }
    }
    found.sort();
    found
}

/// Contents of all files, wherever they are.
fn contents(pc: &Pc) -> Vec<String> {
    let all = crate::plan::tests::snapshot(&pc.dir.path().join("pc"));
    let files = all.iter().filter(|(path, ..)| path.is_file());
    files.map(|(path, ..)| read(path)).collect()
}

/// Two files to replace, two new ones, one of them in new folders, and an empty folder.
fn mixed() -> Pc {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, "new.txt", "saved new");
    pc.save(ID, "x/y/z.txt", "saved deep");
    pc.save(ID, "sub/b.txt", "saved too");
    pc.entry(ID, "dir", "empty/inner", "");
    pc.put("a.txt", "mine", Duration::ZERO);
    pc.put("sub/b.txt", "mine too", Duration::days(3));
    pc.put("sub/other.txt", "not in the backup", Duration::ZERO);
    pc
}

const ALL_UNDONE: [u64; 4] = [2, 2, 0, 0];

#[test]
fn a_rollback_brings_everything_back() {
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [3, 2, 0, 0, 0, 0]);
    assert_ne!(state(&pc), before);
    let result = undo(&pc, &report);
    assert_eq!(result.status, RollbackStatus::Finished);
    assert_eq!(numbers(&result), ALL_UNDONE, "{result:?}");
    assert_eq!(state(&pc), before);
    // The folder for old files stays.
    let copy = log(&pc, &report).records;
    let copy = copy.iter().find_map(|r| r.backup_copy.clone()).unwrap();
    assert!(!copy.exists() && copy.parent().unwrap().is_dir());
    let summary = log(&pc, &report).report.rollback.unwrap();
    assert_eq!(summary.status, RollbackStatus::Finished);
    assert!(summary.finished_at.is_some());
    assert_eq!((summary.restored, summary.deleted), (2, 2));
}

/// Also if a later restore has written the same files: with the old log and with a new one.
#[test]
fn a_second_rollback_changes_nothing() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let old_log = log(&pc, &report);
    fs::write(pc.at("new.txt"), "changed").unwrap();
    let first = undo(&pc, &report);
    assert_eq!(numbers(&first), [2, 1, 1, 0]);
    let again = |log: &RestoreLog| {
        let before = crate::plan::tests::snapshot(pc.dir.path());
        assert_eq!(Undo::new(&pc).run(log), first);
        assert_eq!(crate::plan::tests::snapshot(pc.dir.path()), before);
    };
    again(&old_log);
    again(&log(&pc, &report));
    // Its content is the restored one now.
    let later = restore(&pc, S::Overwrite);
    assert_eq!(later.files.overwritten, 3);
    again(&old_log);
    assert_eq!(numbers(&undo(&pc, &later)), [3, 1, 0, 0]);
    assert_eq!(read(pc.at("new.txt")), "changed");
}

#[test]
fn files_beside_others_are_deleted() {
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Rename);
    assert_eq!(report.files.renamed, 2);
    assert_eq!(numbers(&undo(&pc, &report)), [0, 4, 0, 0]);
    assert_eq!(state(&pc), before);
}

/// Skipped and identical files are not of the restore.
#[test]
fn files_that_were_not_written_stay() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, "same.txt", "same");
    pc.put("a.txt", "mine", Duration::ZERO);
    pc.put("same.txt", "same", Duration::ZERO);
    let before = state(&pc);
    let report = restore(&pc, S::Skip);
    let result = undo(&pc, &report);
    assert_eq!(numbers(&result), [0; 4]);
    assert_eq!(result.status, RollbackStatus::Finished);
    assert_eq!(state(&pc), before);
}

/// FR-13-19, with contents of another and of the same size.
#[test]
fn changed_files_stay() {
    for (new, replaced) in [("longer than before", "x"), ("SAVED new", "SAVED")] {
        let pc = mixed();
        let report = restore(&pc, S::Overwrite);
        fs::write(pc.at("new.txt"), new).unwrap();
        fs::write(pc.at("a.txt"), replaced).unwrap();
        fs::write(pc.at("x/y/mine.txt"), "mine").unwrap();
        let result = undo(&pc, &report);
        assert_eq!(result.status, RollbackStatus::Finished);
        assert_eq!(numbers(&result), [1, 1, 2, 0]);
        let names = |path: &PathBuf| path.file_name().unwrap().to_str().unwrap().to_owned();
        let kept: Vec<_> = result.kept_changed.iter().map(names).collect();
        assert_eq!(kept, ["a.txt", "new.txt"]);
        assert_eq!(read(pc.at("new.txt")), new);
        assert_eq!(read(pc.at("a.txt")), replaced);
        // The saved copy stays, and so does a folder with a file.
        let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
        assert_eq!(read(copy), "mine");
        assert_eq!(read(pc.at("x/y/mine.txt")), "mine");
        assert!(!pc.at("x/y/z.txt").exists() && !pc.at("empty").exists());
    }
}

/// The restored file or its whole folder is deleted: the old file returns.
#[test]
fn the_old_file_returns_to_a_free_place() {
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    fs::rename(pc.at("a.txt"), pc.dir.path().join("a.txt")).unwrap();
    fs::rename(pc.at("new.txt"), pc.dir.path().join("new.txt")).unwrap();
    fs::rename(pc.at("sub"), pc.dir.path().join("sub")).unwrap();
    assert_eq!(numbers(&undo(&pc, &report)), [2, 1, 0, 0]);
    assert_eq!(read(pc.at("a.txt")), "mine");
    assert_eq!(read(pc.at("sub/b.txt")), "mine too");
    fs::rename(pc.dir.path().join("sub/other.txt"), pc.at("sub/other.txt")).unwrap();
    assert_eq!(state(&pc), before);
}

/// Without the old file the restored one is all the user has.
#[test]
fn a_restored_file_stays_if_the_old_one_is_gone() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
    let aside = pc.dir.path().join("aside");
    fs::rename(&copy, &aside).unwrap();
    let result = undo(&pc, &report);
    assert_eq!(result.status, RollbackStatus::Incomplete);
    assert_eq!(numbers(&result), [1, 2, 0, 1]);
    assert_eq!(result.errors[0].code, Code::OldFileMissing);
    assert_eq!(read(pc.at("a.txt")), "saved");
    // It is there again.
    fs::rename(&aside, &copy).unwrap();
    let result = undo(&pc, &report);
    assert_eq!(numbers(&result), ALL_UNDONE);
    assert_eq!(read(pc.at("a.txt")), "mine");
}

/// A stop after any number of files, and then the rest.
#[test]
fn a_stopped_rollback_goes_on() {
    for stop_after in 1..=4 {
        let pc = mixed();
        let before = state(&pc);
        let report = restore(&pc, S::Overwrite);
        let undo_ = Undo::new(&pc);
        let left = Cell::new(stop_after);
        let stop = |is_done: bool, _: &Path| {
            left.set(left.get() - i32::from(is_done));
            if left.get() == 0 {
                undo_.cancel.cancel();
            }
            Ok(())
        };
        let mut first = Undo::new(&pc);
        first.cancel = undo_.cancel.clone();
        first.on_remove = &stop;
        let result = first.run(&log(&pc, &report));
        assert_eq!(result.status, RollbackStatus::Cancelled);
        assert_eq!(result.restored + result.deleted, stop_after as u64);
        let summary = log(&pc, &report).report.rollback.unwrap();
        assert_eq!(summary.status, RollbackStatus::Cancelled);
        // The file in work is finished.
        let copies = log(&pc, &report).records;
        let copies = copies.iter().filter_map(|r| r.backup_copy.as_ref());
        assert_eq!(
            copies.filter(|c| !c.exists()).count() as u64,
            result.restored
        );
        let result = undo(&pc, &report);
        assert_eq!(result.status, RollbackStatus::Finished);
        assert_eq!(numbers(&result), ALL_UNDONE);
        assert_eq!(state(&pc), before);
    }
}

/// A later restore writes files again whose rollback was done, while others had failed.
#[test]
fn a_repeated_rollback_leaves_a_later_restore_alone() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let mut failing = Undo::new(&pc);
    failing.on_remove = &|_, path| match path.ends_with("a.txt") {
        true => Err(io::Error::other("no")),
        false => Ok(()),
    };
    let result = failing.run(&log(&pc, &report));
    assert_eq!(result.status, RollbackStatus::Incomplete);
    assert_eq!(numbers(&result), [1, 2, 0, 1]);
    let later = restore(&pc, S::Skip);
    assert_eq!(later.files.created, 3);
    let result = undo(&pc, &report);
    assert_eq!(result.status, RollbackStatus::Finished);
    assert_eq!(numbers(&result), ALL_UNDONE);
    assert_eq!(read(pc.at("new.txt")), "saved new");
    assert!(pc.at("empty/inner").is_dir());
}

#[test]
fn the_progress_ends_with_everything() {
    let mut pc = mixed();
    let large = "x".repeat(20 << 20);
    pc.save(ID, "large.bin", &large);
    let report = restore(&pc, S::Overwrite);
    let undo_ = Undo::new(&pc);
    undo_.run(&log(&pc, &report));
    let mut events = undo_.events.take().unwrap();
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        let Event::BackupProgress {
            bytes_done,
            bytes_total,
            files_done,
            files_total,
            current,
        } = event
        else {
            panic!("{event:?}");
        };
        assert!(current.unwrap().starts_with("{DOCUMENTS}"));
        seen.push((bytes_done, bytes_total, files_done, files_total));
    }
    assert!(seen.is_sorted_by_key(|(bytes, ..)| *bytes));
    assert!(seen.len() > 5, "also inside of a file");
    let (bytes, bytes_total, files, files_total) = *seen.last().unwrap();
    assert_eq!((bytes, files), (bytes_total, 5));
    assert_eq!(files_total, 5);
}

#[tokio::test]
async fn the_public_function_undoes() {
    fn check<T: Send>(_: impl Fn(&'static RestoreLog, &'static RestoreContext<'static>) -> T) {}
    check(|log, ctx| rollback_files(log, ctx));
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    let (events, _receiver) = unbounded_channel();
    let ctx = RestoreContext {
        env: &pc.env,
        data_dir: &data_dir(&pc),
        elevation: &MockBroker::new(),
        retry_locked: RetryPolicy::default(),
        events,
        cancel: CancellationToken::new(),
    };
    let result = rollback_files(&log(&pc, &report), &ctx).await.unwrap();
    assert_eq!(numbers(&result), ALL_UNDONE);
    assert_eq!(state(&pc), before);
}
