//! Folders and files that are others than after the restore.

use super::*;

/// The folder of the restored file is a link now, to one with the same content.
#[test]
fn a_link_made_after_the_restore_is_not_followed() {
    for name in ["sub", "x/y", "x"] {
        let pc = mixed();
        let report = restore(&pc, S::Overwrite);
        let other = pc.dir.path().join("other");
        fs::rename(pc.at(name), &other).unwrap();
        link_folder(&pc.at(name), &other);
        let before = crate::plan::tests::snapshot(&other);
        let result = undo(&pc, &report);
        assert_eq!(result.status, RollbackStatus::Incomplete, "{result:?}");
        assert!(result.errors.iter().all(|e| e.code == Code::InvalidPath));
        assert_eq!(crate::plan::tests::snapshot(&other), before, "{name}");
        assert!(fs::symlink_metadata(pc.at(name)).unwrap().is_symlink());
        // The others are undone.
        assert_eq!(read(pc.at("a.txt")), "mine");
        assert!(!pc.at("new.txt").exists());
    }
}

/// The folder for old files is a link now.
#[test]
fn old_files_are_not_taken_through_a_link() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let restored = state(&pc);
    let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
    let folder = copy.parent().unwrap();
    let other = pc.dir.path().join("other");
    fs::rename(folder, &other).unwrap();
    link_folder(folder, &other);
    let mut only_replaced = log(&pc, &report);
    let is_replaced = |r: &JournalRecord| r.action == JournalAction::Overwrite;
    only_replaced.records.retain(is_replaced);
    let result = Undo::new(&pc).run(&only_replaced);
    assert_eq!(numbers(&result), [0, 0, 0, 2]);
    assert!(result.errors.iter().all(|e| e.code == Code::InvalidPath));
    assert_eq!(state(&pc), restored);
    assert_eq!(read(other.join("a.txt")), "mine");
}

/// A link is made at the last moment, between the deletion and the move.
#[test]
fn a_link_made_during_the_rollback_is_noticed() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let other = pc.dir.path().join("other");
    fs::create_dir(&other).unwrap();
    let swap = |is_done: bool, path: &Path| {
        // The file is closed only after this, so its folder cannot be renamed here.
        let is_b = path.ends_with("sub/b.txt");
        if is_b && !is_done && fs::rename(pc.at("sub"), pc.at("moved")).is_ok() {
            link_folder(&pc.at("sub"), &other);
        }
        Ok(())
    };
    let mut undo_ = Undo::new(&pc);
    undo_.on_remove = &swap;
    let result = undo_.run(&log(&pc, &report));
    if cfg!(windows) {
        assert!(!pc.at("moved").exists(), "it is held");
        assert_eq!(numbers(&result), ALL_UNDONE);
    } else {
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
    }
    assert!(contents(&pc).contains(&"mine too".to_owned()));
}

/// Something is in the way of the old file.
#[test]
fn a_folder_at_the_place_stays() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    for name in ["a.txt", "new.txt"] {
        fs::rename(pc.at(name), pc.dir.path().join(name)).unwrap();
        fs::create_dir(pc.at(name)).unwrap();
    }
    let result = undo(&pc, &report);
    assert_eq!(numbers(&result), [1, 1, 2, 0]);
    assert!(pc.at("a.txt").is_dir() && pc.at("new.txt").is_dir());
}

/// A new file gets the free place between the deletion and the move.
#[test]
fn a_file_that_takes_the_place_is_kept() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let take = |is_done: bool, path: &Path| {
        if !is_done && path.ends_with("a.txt") {
            fs::write(path, "new").unwrap();
        }
        Ok(())
    };
    let mut undo_ = Undo::new(&pc);
    undo_.on_move = &take;
    let result = undo_.run(&log(&pc, &report));
    assert_eq!(numbers(&result), [1, 2, 1, 0]);
    assert_eq!(read(pc.at("a.txt")), "new");
    let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
    assert_eq!(read(copy), "mine");
}

/// The drive is not connected: this is not the same as deleted files.
#[cfg(windows)]
#[test]
fn a_missing_drive_is_an_error() {
    let Some(letter) = (b'A'..=b'Z')
        .rev()
        .map(char::from)
        .find(|letter| !Path::new(&format!(r"{letter}:\")).exists())
    else {
        return;
    };
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    let report = restore(&pc, S::Overwrite);
    let mut log = log(&pc, &report);
    log.records.retain(|r| r.action == JournalAction::Create);
    log.records[0].target = format!(r"{letter}:\Game\a.txt").into();
    let result = Undo::new(&pc).run(&log);
    assert_eq!(result.status, RollbackStatus::Incomplete);
    assert_eq!(result.errors[0].code, Code::InvalidPath);
}
