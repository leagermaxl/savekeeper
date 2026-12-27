//! Attributes, creation times and locked files.

use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

use super::*;

const CREATED: OffsetDateTime = time::macros::datetime!(2020-02-02 02:02:02 UTC);

/// Also for a replaced file: Windows would give the new one the creation time of the old one.
#[test]
fn times_and_attributes_are_exact() {
    let mut pc = Pc::new();
    for name in ["new.txt", "old.txt"] {
        let entry = pc.save(ID, name, "saved");
        entry["ctime"] = json!("2020-02-02T02:02:02Z");
        entry["attributes"] = json!(["readonly", "hidden", "system"]);
    }
    pc.save(ID, "plain.txt", "saved");
    let folder = pc.entry(ID, "dir", "folder", "");
    folder["ctime"] = json!("2020-02-02T02:02:02Z");
    folder["attributes"] = json!(["hidden"]);
    pc.put("old.txt", "mine", Duration::ZERO);
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [3, 1, 0, 0, 0, 0]);
    assert_eq!(report.files.without_metadata, 0);
    for (name, attributes) in [("new.txt", 0x7), ("old.txt", 0x7), ("folder", 0x12)] {
        let meta = fs::metadata(pc.at(name)).unwrap();
        assert_eq!(meta.file_attributes(), attributes, "{name}");
        assert_eq!(OffsetDateTime::from(meta.modified().unwrap()), SAVED);
        assert_eq!(OffsetDateTime::from(meta.created().unwrap()), CREATED);
    }
    let plain = fs::metadata(pc.at("plain.txt")).unwrap();
    assert_eq!(plain.file_attributes(), 0x80);
    // For the removal of the test folder.
    for name in ["new.txt", "old.txt"] {
        sk_core::fs::set_attributes(&pc.at(name), 0).unwrap();
    }
}

/// A damaged file is removed although it would be read-only, and a read-only one is replaced.
#[test]
fn read_only_files() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved")["attributes"] = json!(["readonly"]);
    let put = pc.put("a.txt", "mine", Duration::ZERO);
    sk_core::fs::set_attributes(&put.path, 1).unwrap();
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    let mut runner = Runner::new(&pc);
    runner.before_move = &|_, _| Err(io::Error::other("no"));
    let report = runner.run(&backup, &plan);
    assert_eq!(codes(&report), [Code::BackupCopyFailed]);
    check_no_temp_files(&pc);
    let report = Runner::new(&pc).run(&backup, &plan);
    assert_eq!(counts(&report), [0, 1, 0, 0, 0, 0]);
    let log = log(&pc, &report);
    assert!(is_findable(&pc, "a.txt", "mine", &log));
    let copy = log.records[0].backup_copy.clone().unwrap();
    sk_core::fs::set_attributes(&copy, 0).unwrap();
    sk_core::fs::set_attributes(&pc.at("a.txt"), 0).unwrap();
}

#[test]
fn a_locked_file_stays_and_its_program_is_named() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, "b.txt", "saved");
    let put = pc.put("a.txt", "mine", Duration::ZERO);
    // Readable, but nobody may move it.
    let mut options_ = fs::File::options();
    let held = options_.read(true).share_mode(1).open(&put.path).unwrap();
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [1, 0, 0, 0, 0, 1]);
    assert_eq!(codes(&report), [Code::Locked]);
    let issue = &report.errors[0];
    let own = std::process::id();
    assert!(issue.processes.iter().any(|p| p.pid == own), "{issue:?}");
    let name = &issue.processes[0].name;
    assert!(report.not_restored[0].processes.contains(name));
    assert_eq!(read(&put.path), "mine");
    drop(held);
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [0, 1, 0, 0, 1, 0]);
}

fn names(folder: &Path) -> Vec<String> {
    let items = fs::read_dir(folder).unwrap();
    let names = items.map(|item| item.unwrap().file_name().into_string().unwrap());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

/// While a file is held, its folder becomes a link: the next attempt does not follow it.
#[test]
fn a_link_made_between_two_attempts_is_noticed() {
    let mut pc = Pc::new();
    pc.save(ID, "sub/a.txt", "saved");
    pc.put("sub/a.txt", "mine", Duration::ZERO);
    let other = pc.dir.path().join("other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("a.txt.sk-tmp"), "not ours").unwrap();
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    let moves = Cell::new(0);
    let link = |_: &Path, _: &Path| {
        if moves.replace(moves.get() + 1) == 1 {
            fs::rename(pc.at("sub"), pc.at("moved")).unwrap();
            link_folder(&pc.at("sub"), &other);
            return Err(io::Error::from_raw_os_error(32));
        }
        Ok(())
    };
    let mut runner = Runner::new(&pc);
    runner.before_move = &link;
    let report = runner.run(&backup, &plan);
    assert_eq!(codes(&report), [Code::OldFileMoved]);
    assert_eq!(moves.get(), 2, "no move after the link was made");
    assert_eq!(names(&other), ["a.txt.sk-tmp"]);
    assert!(is_findable(&pc, "sub/a.txt", "mine", &log(&pc, &report)));
}

/// The backup has the name in another case: the old file keeps its own one.
#[test]
fn an_old_file_keeps_its_name() {
    for is_back in [false, true] {
        let mut pc = Pc::new();
        pc.save(ID, "save.dat", "saved");
        pc.put("SAVE.dat", "mine", Duration::ZERO);
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let moves = Cell::new(0);
        let fail = |_: &Path, _: &Path| match moves.replace(moves.get() + 1) {
            1 if is_back => Err(io::Error::other("no")),
            _ => Ok(()),
        };
        let mut runner = Runner::new(&pc);
        runner.before_move = &fail;
        let report = runner.run(&backup, &plan);
        let record = log(&pc, &report).records.remove(0);
        assert!(record.target.to_str().unwrap().ends_with("save.dat"));
        let copy = record.backup_copy.unwrap();
        assert!(copy.to_str().unwrap().ends_with("SAVE.dat"), "{copy:?}");
        if is_back {
            assert_eq!(names(&pc.at("")), ["SAVE.dat"]);
            assert_eq!(read(pc.at("SAVE.dat")), "mine");
        } else {
            assert_eq!(names(&pc.at("")), ["save.dat"]);
            assert_eq!(names(copy.parent().unwrap()), ["SAVE.dat"]);
            assert_eq!(read(&copy), "mine");
        }
    }
}

/// The backup has a name that is the short one of another file, if the volume makes them.
#[test]
fn a_short_name_is_not_the_name_of_the_old_file() {
    let mut pc = Pc::new();
    pc.save(ID, "LONGFI~1.TXT", "saved");
    pc.put("longfilename.txt", "mine", Duration::ZERO);
    let has_short_names = pc.at("LONGFI~1.TXT").exists();
    println!("short names: {has_short_names}");
    let report = restore(&pc, S::Overwrite);
    if has_short_names {
        let copy = log(&pc, &report).records.remove(0).backup_copy.unwrap();
        assert!(copy.ends_with("longfilename.txt"), "{copy:?}");
        assert_eq!(read(copy), "mine");
    } else {
        assert_eq!(counts(&report), [1, 0, 0, 0, 0, 0]);
    }
}

/// A file with two names loses only the one that is replaced.
#[test]
fn a_file_with_two_names_can_be_replaced() {
    let mut pc = Pc::new();
    pc.save(ID, "sub/a.txt", "saved");
    pc.put("b.txt", "mine", Duration::ZERO);
    fs::create_dir(pc.at("sub")).unwrap();
    fs::hard_link(pc.at("b.txt"), pc.at("sub/a.txt")).unwrap();
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [0, 1, 0, 0, 0, 0]);
    assert_eq!(read(pc.at("b.txt")), "mine");
    let copy = log(&pc, &report).records.remove(0).backup_copy.unwrap();
    assert!(copy.ends_with("sub/a.txt"), "{copy:?}");
}

/// NTFS sees one name, although `str::to_lowercase` gives two: `ασ` and `ας`.
#[test]
fn greek_names_are_compared_as_by_windows() {
    let mut pc = Pc::new();
    pc.save(ID, "ασ", "first");
    // Two findings, because the folder of the backup is on NTFS as well.
    pc.save(OTHER, "ΑΣ", "second");
    pc.finding(OTHER, r"{DOCUMENTS}\Game");
    let report = restore(&pc, S::Skip);
    assert_eq!(counts(&report), [1, 0, 1, 0, 0, 0]);
    assert_eq!(read(pc.at("ΑΣ (restored)")), "second");
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [0, 0, 0, 0, 2, 0]);
}

/// The file is free again before the last attempt.
#[test]
fn a_short_lock_is_waited_for() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.put("a.txt", "mine", Duration::ZERO);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    // Two failures of each move: sharing violations, then no access, as from a virus scanner.
    let moves = Cell::new(0);
    let busy = |_: &Path, _: &Path| match moves.replace(moves.get() + 1) {
        0 | 1 | 3 => Err(io::Error::from_raw_os_error(32)),
        4 => Err(io::Error::from_raw_os_error(5)),
        _ => Ok(()),
    };
    let mut runner = Runner::new(&pc);
    runner.before_move = &busy;
    let report = runner.run(&backup, &plan);
    assert_eq!(counts(&report), [0, 1, 0, 0, 0, 0]);
    assert_eq!(moves.get(), 6);
}

/// Names that Windows would change without `\\?\`, and a path over 260 characters.
#[test]
fn special_names_are_restored_literally() {
    let mut pc = Pc::new();
    let long = format!("{}/{}/x.txt", "d".repeat(200), "e".repeat(200));
    pc.save(ID, "escaped", "dot")["original_name"] = json!("a.");
    pc.save(ID, "escaped2", "device")["original_name"] = json!("CON");
    let path = pc.backup().join("files").join(ID).join(&long);
    fs::create_dir_all(to_extended(path.parent().unwrap())).unwrap();
    fs::write(to_extended(&path), "long").unwrap();
    pc.entry(ID, "file", &long, "long");
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Skip)).unwrap();
    let report = Runner::new(&pc).run(&backup, &plan);
    assert_eq!(counts(&report), [3, 0, 0, 0, 0, 0]);
    let mut names: Vec<_> = fs::read_dir(pc.at(""))
        .unwrap()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["CON".to_owned(), "a.".to_owned(), "d".repeat(200)]);
    assert_eq!(read(pc.at(&long)), "long");
    assert_eq!(read(pc.at("a.")), "dot");
}
