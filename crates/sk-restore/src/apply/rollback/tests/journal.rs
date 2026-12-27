//! A damaged or forged journal is no way to delete or move anything else.

use sk_core::env::KnownFolder;

use super::*;

/// Rolls back `change(record)` of the overwritten `a.txt`, and checks that it is refused with
/// `code` and that nothing on the disk has changed.
fn check_refused(what: &str, code: Code, change: impl Fn(&Pc, &mut JournalRecord)) {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.put("a.txt", "mine", Duration::ZERO);
    let report = restore(&pc, S::Overwrite);
    let mut log = log(&pc, &report);
    assert_eq!(log.records.len(), 1);
    change(&pc, &mut log.records[0]);
    let before = crate::plan::tests::snapshot(&pc.dir.path().join("pc"));
    let result = Undo::new(&pc).run(&log);
    let found: Vec<_> = result.errors.iter().map(|e| e.code).collect();
    assert_eq!(found, [code], "{what}: {result:?}");
    assert_eq!(result.status, RollbackStatus::Incomplete);
    let after = crate::plan::tests::snapshot(&pc.dir.path().join("pc"));
    assert_eq!(after, before, "{what}");
}

/// A file with the restored content at another place; the record says it was created there.
fn put_restored(pc: &Pc, record: &mut JournalRecord, path: PathBuf) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "saved").unwrap();
    record.action = JournalAction::Create;
    record.backup_copy = None;
    record.target = super::super::super::old_files::plain(&canonical(&path));
    assert!(record.target.starts_with(plain_root(pc)));
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap()
}

fn plain_root(pc: &Pc) -> PathBuf {
    super::super::super::old_files::plain(&canonical(pc.dir.path()))
}

#[test]
fn protected_folders_are_not_touched() {
    for folder in [KnownFolder::WinDir, KnownFolder::ProgramFiles] {
        check_refused("system", Code::ProtectedLocation, |pc, record| {
            let folder = pc.env.known_folder(folder).unwrap();
            put_restored(pc, record, folder.join("Some/a.txt"));
        });
    }
    check_refused("journals", Code::ProtectedLocation, |pc, record| {
        put_restored(pc, record, data_dir(pc).join(RESTORES).join("a.txt"));
    });
}

/// The only copy of a file of the user has a known content too. The folder may be written in
/// another case.
#[test]
fn a_saved_old_file_is_not_deleted() {
    for is_renamed in [false, cfg!(windows)] {
        check_refused("an old file", Code::ProtectedLocation, |_, record| {
            let copy = record.backup_copy.take().unwrap();
            record.action = JournalAction::Create;
            record.size = Some(4);
            record.blake3 = Some(blake3::hash(b"mine").to_hex().to_string());
            record.target = match is_renamed {
                true => copy
                    .to_str()
                    .unwrap()
                    .replace(OLD_FILES, ".SaveKeeper-RESTORE-backup")
                    .into(),
                false => copy.clone(),
            };
            // Not even as a temporary file.
            record.status = JournalStatus::Pending;
            record.temp = Some(record.target.with_file_name("a.txt.sk-tmp"));
            fs::write(copy.with_file_name("a.txt.sk-tmp"), "x").unwrap();
        });
    }
}

#[test]
fn paths_that_a_restore_does_not_write_are_refused() {
    check_refused("relative", Code::JournalFailed, |_, record| {
        record.target = PathBuf::from("a.txt");
        record.backup_copy = None;
        record.action = JournalAction::Create;
    });
    check_refused("no name", Code::JournalFailed, |pc, record| {
        record.target = pc.dir.path().ancestors().last().unwrap().to_path_buf();
        record.backup_copy = None;
        record.action = JournalAction::Create;
    });
    check_refused("no hash", Code::JournalFailed, |_, record| {
        record.blake3 = None;
    });
    check_refused("no size", Code::JournalFailed, |_, record| {
        record.size = None;
    });
    check_refused("no copy", Code::JournalFailed, |_, record| {
        record.backup_copy = None;
    });
    #[cfg(windows)]
    check_refused("a stream", Code::JournalFailed, |_, record| {
        let mut stream = record.target.clone().into_os_string();
        stream.push(":x");
        record.target = stream.into();
        record.backup_copy = None;
        record.action = JournalAction::Create;
    });
}

#[test]
fn old_files_come_only_from_their_folder() {
    check_refused("a file of the user", Code::JournalFailed, |pc, record| {
        let other = pc.put("other/a.txt", "private", Duration::ZERO).path;
        record.backup_copy = Some(other);
    });
    check_refused("of another folder", Code::JournalFailed, |pc, record| {
        let copy = record.backup_copy.clone().unwrap();
        let other = copy.parent().unwrap().join("deeper/a.txt");
        fs::create_dir(other.parent().unwrap()).unwrap();
        fs::write(&other, "of another folder").unwrap();
        assert!(copy.exists() && pc.dir.path().exists());
        record.backup_copy = Some(other);
    });
    check_refused("a way out", Code::JournalFailed, |_, record| {
        let copy = record.backup_copy.clone().unwrap();
        record.backup_copy = Some(copy.parent().unwrap().join("../a.txt"));
    });
    check_refused("a folder", Code::JournalFailed, |_, record| {
        let copy = record.backup_copy.clone().unwrap();
        let folder = copy.with_file_name("folder");
        fs::create_dir(&folder).unwrap();
        record.backup_copy = Some(folder);
    });
}

/// Only names that a restore gives, in the folder of the file, and no more than the content.
#[test]
fn only_own_temporary_files_are_deleted() {
    let pending = |record: &mut JournalRecord, temp: PathBuf| {
        fs::write(&temp, "of the user").unwrap();
        record.status = JournalStatus::Pending;
        record.temp = Some(temp);
    };
    for name in ["other.txt", "a.txt.sk-tmp.txt", "a.txt.sk-tmpx"] {
        check_refused(name, Code::JournalFailed, |_, record| {
            pending(record, record.target.with_file_name(name));
        });
    }
    check_refused("elsewhere", Code::JournalFailed, |pc, record| {
        pending(record, pc.dir.path().join("a.txt.sk-tmp"));
    });

    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    let report = restore(&pc, S::Overwrite);
    let mut log = log(&pc, &report);
    let record = log.records.last_mut().unwrap();
    let temp = record.target.with_file_name("a.txt.sk-tmp2");
    pending(record, temp.clone());
    let result = Undo::new(&pc).run(&log);
    assert_eq!(result.status, RollbackStatus::Finished);
    assert_eq!(read(temp), "of the user", "larger than the restored file");
    assert_eq!(read(pc.at("a.txt")), "saved", "not from this record");
}

/// Folders of the user, and those for old files, even if they are empty.
#[test]
fn a_folder_record_deletes_only_empty_folders() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.put("a.txt", "mine", Duration::ZERO);
    let report = restore(&pc, S::Overwrite);
    let copy = log(&pc, &report).records[0].backup_copy.clone().unwrap();
    assert_eq!(numbers(&undo(&pc, &report)), [1, 0, 0, 0]);
    let later = restore(&pc, S::Skip);
    let mut log = log(&pc, &later);
    let record = |target: &Path| JournalRecord {
        action: JournalAction::CreateDir,
        status: JournalStatus::Done,
        finding_id: None,
        entry: None,
        target: target.to_path_buf(),
        temp: None,
        backup_copy: None,
        size: None,
        blake3: None,
        backup_blake3: None,
        code: None,
    };
    let game = pc.at("");
    log.records = copy.ancestors().skip(1).take(3).map(record).collect();
    log.records.push(record(&game));
    log.records.push(record(&game.join("a.txt")));
    log.records.push(record(&game.join("missing")));
    let before = crate::plan::tests::snapshot(&pc.dir.path().join("pc"));
    let result = Undo::new(&pc).run(&log);
    assert_eq!(numbers(&result), [0; 4], "{result:?}");
    let after = crate::plan::tests::snapshot(&pc.dir.path().join("pc"));
    assert_eq!(after, before);
}

/// A power loss may take the last lines about new files: those files stay, and no file of the
/// user is lost.
#[test]
fn a_journal_cut_at_any_line_loses_nothing() {
    let pc = mixed();
    let lines = {
        let report = restore(&pc, S::Overwrite);
        read(data_dir(&pc).join(&report.journal_path))
            .lines()
            .count()
    };
    for left in 0..=lines {
        let pc = mixed();
        let own = contents(&pc);
        let report = restore(&pc, S::Overwrite);
        let path = data_dir(&pc).join(&report.journal_path);
        let journal = read(&path);
        let cut: String = journal.split_inclusive('\n').take(left).collect();
        // The next line is torn.
        let torn = journal.split_inclusive('\n').nth(left).unwrap_or("");
        fs::write(&path, format!("{cut}{}", &torn[..torn.len() / 2])).unwrap();
        let result = undo(&pc, &report);
        assert_eq!(result.failed, 0, "{left}: {result:?}");
        let now = contents(&pc);
        assert!(own.iter().all(|content| now.contains(content)), "{left}");
        assert_eq!(read(pc.at("sub/other.txt")), "not in the backup");
    }
}

/// The marks of a rollback that has crashed while it wrote one.
#[test]
fn torn_and_damaged_marks_are_ignored() {
    let pc = mixed();
    let before = state(&pc);
    let report = restore(&pc, S::Overwrite);
    let path = data_dir(&pc)
        .join(RESTORES)
        .join(format!("{}.rollback.jsonl", report.restore_id));
    fs::write(
        &path,
        "damaged\n{\"n\":999,\"mark\":\"deleted\"}\n{\"n\":0,\"mar",
    )
    .unwrap();
    assert_eq!(numbers(&undo(&pc, &report)), ALL_UNDONE);
    assert_eq!(state(&pc), before);
    let marks = read(&path);
    // Nothing was added to the torn line.
    assert_eq!(marks.lines().nth(2), Some("{\"n\":0,\"mar"));
    let whole = marks.lines().skip(3);
    assert!(whole.clone().count() >= 4 && whole.clone().all(|line| line.ends_with("\"}")));
}
