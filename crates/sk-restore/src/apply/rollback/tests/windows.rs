//! Attributes, creation times, names and locked files.

use std::os::windows::fs::OpenOptionsExt;

use serde_json::json;
use sk_core::fs::set_attributes;

use super::super::super::old_files::plain;
use super::super::super::tests::codes;
use super::*;
use crate::plan::tests::SAVED;

const READ_ONLY: u32 = 0x1;
const HIDDEN: u32 = 0x2;
const ARCHIVE: u32 = 0x20;

/// Read-only, hidden, without `ARCHIVE`, and with an old creation time; the restored files are
/// read-only too.
#[test]
fn the_look_of_old_files_comes_back() {
    let mut pc = Pc::new();
    let looks = [
        ("a.txt", READ_ONLY),
        ("b.txt", HIDDEN),
        ("c.txt", READ_ONLY | HIDDEN | ARCHIVE),
        ("d.txt", 0),
    ];
    for (name, attributes) in looks {
        let entry = pc.save(ID, name, "saved");
        entry["attributes"] = json!(["readonly"]);
        entry["ctime"] = json!("2020-02-02T02:02:02Z");
        let path = pc.put(name, "mine", Duration::days(9)).path;
        let created = (SAVED - Duration::days(100)).into();
        let times = std::os::windows::fs::FileTimesExt::set_created(fs::FileTimes::new(), created);
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_times(times).unwrap();
        drop(file);
        set_attributes(&path, attributes).unwrap();
    }
    pc.save(ID, "new.txt", "saved")["attributes"] = json!(["readonly", "hidden"]);
    pc.entry(ID, "dir", "folder", "")["attributes"] = json!(["readonly", "hidden"]);
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [2, 4, 0, 0, 0, 0]);
    // The saved copies have it already.
    for (record, (_, attributes)) in log(&pc, &report).records.iter().zip(looks) {
        let copy = fs::metadata(record.backup_copy.as_ref().unwrap()).unwrap();
        let now = super::super::super::moves::attributes(&copy) & 0x23;
        assert_eq!(now, attributes, "{record:?}");
    }
    assert_eq!(numbers(&undo(&pc, &report)), [4, 1, 0, 0]);
    assert_eq!(state(&pc), before);
    // For the removal of the test folder.
    for (name, _) in looks {
        set_attributes(&pc.at(name), 0).unwrap();
    }
}

/// A file that could not be deleted is read-only again.
#[test]
fn a_failed_deletion_changes_nothing() {
    let mut pc = Pc::new();
    pc.save(ID, "new.txt", "saved")["attributes"] = json!(["readonly"]);
    let report = restore(&pc, S::Overwrite);
    let restored = state(&pc);
    let mut undo_ = Undo::new(&pc);
    undo_.on_remove = &|_, _| Err(io::Error::other("no"));
    assert_eq!(numbers(&undo_.run(&log(&pc, &report))), [0, 0, 0, 1]);
    assert_eq!(state(&pc), restored);
    assert_eq!(numbers(&undo(&pc, &report)), [0, 1, 0, 0]);
}

/// The backup had the name in another case.
#[test]
fn the_old_name_comes_back() {
    let mut pc = Pc::new();
    pc.save(ID, "save.dat", "saved");
    pc.save(ID, "ασ", "saved");
    pc.put("SAVE.dat", "mine", Duration::ZERO);
    pc.put("ΑΣ", "mine", Duration::ZERO);
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    assert_eq!(report.files.overwritten, 2);
    assert_eq!(numbers(&undo(&pc, &report)), [2, 0, 0, 0]);
    assert_eq!(state(&pc), before);
}

/// The backup had a short name; meanwhile the user has a new file with the long one.
#[test]
fn a_short_name_returns_as_the_long_one() {
    for is_taken in [false, true] {
        let mut pc = Pc::new();
        pc.save(ID, "LONGFI~1.TXT", "saved");
        pc.put("longfilename.txt", "mine", Duration::ZERO);
        if !pc.at("LONGFI~1.TXT").exists() {
            println!("this volume makes no short names");
            return;
        }
        let before = state(&pc);
        let report = restore(&pc, S::Overwrite);
        assert_eq!(report.files.overwritten, 1);
        if is_taken {
            fs::write(pc.at("longfilename.txt"), "new").unwrap();
            let restored = state(&pc);
            let result = undo(&pc, &report);
            assert_eq!(numbers(&result), [0, 0, 1, 0]);
            assert!(result.kept_changed[0].ends_with("longfilename.txt"));
            assert_eq!(state(&pc), restored);
        } else {
            assert_eq!(numbers(&undo(&pc, &report)), [1, 0, 0, 0]);
            assert_eq!(state(&pc), before);
        }
    }
}

/// The restored file or the saved old one is held: neither is touched, and it is said by whom.
#[test]
fn a_locked_file_is_an_error() {
    for is_copy in [false, true] {
        let pc = mixed();
        let before = state(&pc);
        let report = restore(&pc, S::Overwrite);
        let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
        let path = if is_copy { copy } else { pc.at("a.txt") };
        // Anybody may read it, nobody may move it.
        let held = fs::File::options().read(true).share_mode(1).open(&path);
        let held = held.unwrap();
        let result = undo(&pc, &report);
        assert_eq!(numbers(&result), [1, 2, 0, 1], "{result:?}");
        let error = &result.errors[0];
        assert_eq!(error.code, Code::Locked);
        let own = std::process::id();
        assert!(error.processes.iter().any(|p| p.pid == own), "{error:?}");
        assert_eq!(read(pc.at("a.txt")), "saved");
        drop(held);
        assert_eq!(numbers(&undo(&pc, &report)), ALL_UNDONE);
        assert_eq!(state(&pc), before);
    }
}

/// While a file is compared and deleted nobody can write to it or put another in its place.
#[test]
fn a_file_cannot_change_before_its_deletion() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let new = pc.dir.path().join("new");
    fs::write(&new, "a newer save").unwrap();
    let tries = Cell::new(0);
    let change = |is_done: bool, path: &Path| {
        if !is_done && path.is_file() {
            tries.set(tries.get() + 1);
            assert!(fs::File::options().append(true).open(path).is_err());
            assert!(fs::rename(&new, path).is_err());
            assert!(fs::remove_file(path).is_err());
        }
        Ok(())
    };
    let mut undo_ = Undo::new(&pc);
    undo_.on_remove = &change;
    assert_eq!(numbers(&undo_.run(&log(&pc, &report))), ALL_UNDONE);
    assert_eq!(tries.get(), 4);
}

/// A program that lets others do anything, as a virus scanner, does not hinder.
#[test]
fn a_reader_does_not_hinder() {
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    let open = |name| fs::File::open(pc.at(name)).unwrap();
    let readers = [open("a.txt"), open("new.txt"), open("x/y/z.txt")];
    let result = undo(&pc, &report);
    assert_eq!(numbers(&result), ALL_UNDONE, "{result:?}");
    assert_eq!(state(&pc), before);
    drop(readers);
}

/// A file that is only in the cloud cannot be compared without a download.
#[test]
fn a_file_only_in_the_cloud_stays() {
    const OFFLINE: u32 = 0x1000;
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    set_attributes(&pc.at("new.txt"), OFFLINE).unwrap();
    let result = undo(&pc, &report);
    assert_eq!(numbers(&result), [2, 1, 0, 1]);
    assert_eq!(result.errors[0].code, Code::CloudOnly);
    assert!(pc.at("new.txt").exists());
}

/// Names that Windows would change without `\\?\`, and a path over 260 characters.
#[test]
fn special_names_are_undone() {
    let mut pc = Pc::new();
    let long = format!("{}/{}/x.txt", "d".repeat(100), "e".repeat(200));
    pc.save(ID, "escaped", "dot")["original_name"] = json!("a.");
    pc.save(ID, "escaped2", "device")["original_name"] = json!("CON");
    let path = pc.backup().join("files").join(ID).join(&long);
    fs::create_dir_all(to_extended(path.parent().unwrap())).unwrap();
    fs::write(to_extended(&path), "long").unwrap();
    pc.entry(ID, "file", &long, "long");
    let before = state(&pc);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Skip)).unwrap();
    let report = Runner::new(&pc).run(&backup, &plan);
    assert_eq!(codes(&report), []);
    assert_eq!(numbers(&undo(&pc, &report)), [0, 3, 0, 0]);
    assert_eq!(state(&pc), before);
}

/// A file system that keeps the name of a deleted file as long as somebody reads it.
#[test]
fn a_name_that_is_still_in_use_is_waited_for() {
    // The reader ends in time, or not.
    for closes_at in [Some(1), None] {
        let mut pc = Pc::new();
        pc.save(ID, "a.txt", "saved");
        pc.put("a.txt", "mine", Duration::ZERO);
        let before = state(&pc);
        let report = restore(&pc, S::Overwrite);
        let reader = RefCell::new(Some(File::open(pc.at("a.txt")).unwrap()));
        let moves = Cell::new(0);
        let read_on = |is_done: bool, _: &Path| {
            if !is_done && closes_at == Some(moves.replace(moves.get() + 1)) {
                reader.take();
            }
            Ok(())
        };
        let mut undo_ = Undo::new(&pc);
        undo_.is_plain = true;
        undo_.on_move = &read_on;
        let result = undo_.run(&log(&pc, &report));
        if closes_at.is_some() {
            assert_eq!(numbers(&result), [1, 0, 0, 0], "{result:?}");
            assert_eq!(moves.get(), 2);
        } else {
            assert_eq!(moves.get(), 3, "all attempts");
            assert_eq!(result.status, RollbackStatus::Incomplete);
            assert_eq!(numbers(&result), [0, 0, 0, 1], "{result:?}");
            assert_eq!(result.errors[0].code, Code::OldFileMoved);
            // Another rollback while it is still read, and one after that.
            let result = undo(&pc, &report);
            assert_eq!(result.status, RollbackStatus::Incomplete);
            assert_eq!(numbers(&result), [0, 0, 0, 1], "{result:?}");
            reader.take();
            assert_eq!(numbers(&undo(&pc, &report)), [1, 0, 0, 0]);
        }
        assert_eq!(state(&pc), before);
    }
}

/// The same with a file in a folder that is to go: the restored one, or the temporary one of a
/// crash. A later rollback knows it by its mark.
#[test]
fn a_folder_with_a_file_that_is_going_is_not_done() {
    for is_temp in [false, true] {
        let pc = mixed();
        let before = state(&pc);
        let report = restore(&pc, S::Overwrite);
        let mut log = log(&pc, &report);
        let mut path = pc.at("x/y/z.txt");
        if is_temp {
            let record = log.records.iter_mut().find(|r| r.target == path).unwrap();
            record.status = JournalStatus::Pending;
            path = record.temp.clone().unwrap();
            fs::rename(&record.target, &path).unwrap();
        }
        let reader = File::open(&path).unwrap();
        let mut plain = Undo::new(&pc);
        plain.is_plain = true;
        let results = [plain.run(&log), Undo::new(&pc).run(&log)];
        let deleted = if is_temp { 1 } else { 2 };
        for result in results {
            assert_eq!(result.status, RollbackStatus::Incomplete);
            // `y`; for `x` it is just a folder that is not empty.
            assert_eq!(numbers(&result), [2, deleted, 0, 1], "{result:?}");
            assert_eq!(result.errors[0].code, Code::AccessDenied);
        }
        drop(reader);
        let result = Undo::new(&pc).run(&log);
        assert_eq!(result.status, RollbackStatus::Finished);
        assert_eq!(state(&pc), before);
    }
}

/// Nobody has any rights on the file, until this is dropped.
struct NoRights(PathBuf);

impl NoRights {
    fn new(path: PathBuf) -> Self {
        icacls(&path, &["/deny", "*S-1-1-0:(F)"]);
        let file = Self(path);
        assert!(file.0.canonicalize().is_err());
        file
    }
}

impl Drop for NoRights {
    fn drop(&mut self) {
        icacls(&self.0, &["/remove:d", "*S-1-1-0"]);
    }
}

fn icacls(path: &Path, args: &[&str]) {
    let mut command = std::process::Command::new("icacls");
    let output = command.arg(plain(path)).args(args).output().unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// Things of the user in a created folder that cannot be opened are not files that are going:
/// the folder is not empty and stays, and that is no error.
#[test]
fn a_folder_with_what_cannot_be_opened_just_stays() {
    for case in ["link", "no rights", "name of a deleted file", "going"] {
        let pc = mixed();
        let report = restore(&pc, S::Overwrite);
        let things = RefCell::new((None, None));
        let is_put = Cell::new(false);
        // Before the step after the deletion of `z.txt`.
        let put = |_: bool, _: &Path| {
            let deleted = pc.at("x/y/z.txt");
            if deleted.exists() || is_put.replace(true) {
                return Ok(());
            }
            let path = match case {
                "name of a deleted file" => deleted,
                _ => pc.at("x/y/mine.txt"),
            };
            if case == "link" {
                dangling(&pc, &path);
                return Ok(());
            }
            fs::write(&path, "mine").unwrap();
            if case == "going" {
                things.borrow_mut().0 = Some(File::open(&path).unwrap());
                delete_on_close(path);
            } else {
                things.borrow_mut().1 = Some(NoRights::new(path));
            }
            Ok(())
        };
        let mut undo_ = Undo::new(&pc);
        undo_.on_remove = &put;
        let result = undo_.run(&log(&pc, &report));
        assert_eq!(
            result.status,
            RollbackStatus::Finished,
            "{case}: {result:?}"
        );
        assert_eq!(numbers(&result), ALL_UNDONE, "{case}");
        assert!(is_put.get() && pc.at("x/y").is_dir(), "{case}");
        assert!(!pc.at("empty").exists());
    }
}

/// Something of the user gets to the place of the old file just before it returns.
#[test]
fn what_takes_the_place_of_an_old_file_stays() {
    for is_link in [true, false] {
        let mut pc = Pc::new();
        pc.save(ID, "a.txt", "saved");
        pc.put("a.txt", "mine", Duration::ZERO);
        let report = restore(&pc, S::Overwrite);
        let no_rights = RefCell::new(None);
        let moves = Cell::new(0);
        let put = |_: bool, path: &Path| {
            moves.set(moves.get() + 1);
            if is_link {
                dangling(&pc, path);
            } else {
                fs::write(path, "of another program").unwrap();
                *no_rights.borrow_mut() = Some(NoRights::new(path.to_path_buf()));
            }
            Ok(())
        };
        let mut undo_ = Undo::new(&pc);
        undo_.on_move = &put;
        let result = undo_.run(&log(&pc, &report));
        assert_eq!(moves.get(), 1, "no other attempt");
        assert_eq!(result.status, RollbackStatus::Finished, "{result:?}");
        assert_eq!(numbers(&result), [0, 0, 1, 0], "{result:?}");
        let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
        assert_eq!(read(copy), "mine");
    }
}

/// A folder link whose target is gone.
fn dangling(pc: &Pc, link: &Path) {
    let target = pc.dir.path().join("target");
    fs::create_dir(&target).unwrap();
    // `mklink` does not know extended paths.
    link_folder(&plain(link), &target);
    fs::rename(&target, pc.dir.path().join("moved")).unwrap();
    assert!(link.canonicalize().is_err());
}

/// The old file is back, but the temporary one of a crash is locked: the file is counted when
/// the rest is done, whether the first run ended with an error or was stopped.
#[test]
fn a_locked_temporary_file_is_dealt_with_later() {
    for is_stopped in [false, true] {
        let mut pc = Pc::new();
        pc.save(ID, "a.txt", "saved");
        pc.put("a.txt", "mine", Duration::ZERO);
        let before = state(&pc);
        let report = restore(&pc, S::Overwrite);
        let mut log = log(&pc, &report);
        // As if the program had ended between the two moves.
        log.records[0].status = JournalStatus::Pending;
        let temp = pc.at("a.txt.sk-tmp");
        assert_eq!(log.records[0].temp.as_ref(), Some(&temp));
        fs::rename(pc.at("a.txt"), &temp).unwrap();
        let held = File::options().read(true).share_mode(1).open(&temp);
        let held = held.unwrap();
        let cancel = CancellationToken::new();
        let stop = |is_done: bool, _: &Path| {
            if is_done && is_stopped {
                cancel.cancel();
            }
            Ok(())
        };
        let mut undo_ = Undo::new(&pc);
        undo_.on_move = &stop;
        undo_.cancel = cancel.clone();
        let result = undo_.run(&log);
        let expected = match is_stopped {
            true => RollbackStatus::Cancelled,
            false => RollbackStatus::Incomplete,
        };
        assert_eq!(result.status, expected);
        assert_eq!(read(pc.at("a.txt")), "mine");
        drop(held);
        let result = Undo::new(&pc).run(&log);
        assert_eq!(result.status, RollbackStatus::Finished);
        assert_eq!(numbers(&result), [1, 0, 0, 0]);
        assert_eq!(state(&pc), before);
    }
}

/// The user has the folder for old files already, written in another way.
#[test]
fn the_folder_for_old_files_may_have_another_case() {
    let pc = mixed();
    let home = pc.env.known_folder(sk_core::env::KnownFolder::Home);
    fs::create_dir(home.unwrap().join(".SaveKeeper-Restore-Backup")).unwrap();
    let report = restore(&pc, S::Overwrite);
    let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
    assert!(copy
        .to_str()
        .unwrap()
        .contains(".SaveKeeper-Restore-Backup"));
    assert_eq!(numbers(&undo(&pc, &report)), ALL_UNDONE);
    assert_eq!(read(pc.at("a.txt")), "mine");
}
