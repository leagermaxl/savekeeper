//! What gets on the disk, the strategies, and the journal.

use super::*;

/// A tree is restored with its times and attributes; the second time everything is there.
#[test]
fn a_tree_is_restored_once() {
    let mut pc = Pc::new();
    pc.save(ID, "root.txt", "one");
    pc.save(ID, "deep/er/empty.txt", "");
    pc.save(ID, "deep/er/save.dat", &"x".repeat(300_000))["attributes"] =
        json!(["hidden", "archive"]);
    pc.entry(ID, "dir", "empty/folder", "");
    let report = restore(&pc, S::Skip);
    assert_eq!(counts(&report), [4, 0, 0, 0, 0, 0]);
    assert_eq!(report.files.written_bytes, 300_003);
    assert_eq!(report.files.without_metadata, 0);
    assert_eq!(read(pc.at("deep/er/empty.txt")), "");
    assert_eq!(read(pc.at("deep/er/save.dat")).len(), 300_000);
    assert!(pc.at("empty/folder").is_dir());
    for name in ["root.txt", "deep/er/save.dat", "empty/folder"] {
        let modified = fs::metadata(pc.at(name)).unwrap().modified().unwrap();
        assert_eq!(OffsetDateTime::from(modified), SAVED, "{name}");
    }

    let log = log(&pc, &report);
    let done = |record: &JournalRecord| record.status == JournalStatus::Done;
    assert!(log.records.iter().all(done), "{:#?}", log.records);
    let of = |action| {
        let records = log.records.iter().filter(move |r| r.action == action);
        records.map(|record| record.target.clone())
    };
    let folders: Vec<PathBuf> = of(JournalAction::CreateDir).collect();
    let expected = ["", "deep", "deep/er", "empty", "empty/folder"];
    let real = |name: &str| super::super::old_files::plain(&pc.at(name).canonicalize().unwrap());
    assert_eq!(folders, expected.map(real));
    let files: Vec<PathBuf> = of(JournalAction::Create).collect();
    let expected = ["root.txt", "deep/er/empty.txt", "deep/er/save.dat"];
    assert_eq!(files, expected.map(real));
    let record = &log.records[1];
    assert_eq!(record.size, Some(3));
    let hash = blake3::hash(b"one").to_hex().to_string();
    assert_eq!(record.blake3, Some(hash));
    assert_eq!(record.entry, Some(format!("files/{ID}/root.txt")));
    assert_eq!(record.finding_id, Some(id(ID)));

    let before = snapshot(&pc.at(""));
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [0, 0, 0, 0, 4, 0]);
    assert_eq!(snapshot(&pc.at("")), before);
}

#[test]
fn a_replaced_file_is_kept() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, "sub/b.txt", "saved too");
    pc.put("a.txt", "mine", Duration::ZERO);
    pc.put("sub/b.txt", "mine too", Duration::ZERO);
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [0, 2, 0, 0, 0, 0]);
    assert_eq!(read(pc.at("a.txt")), "saved");
    assert_eq!(read(pc.at("sub/b.txt")), "saved too");
    let log = log(&pc, &report);
    let copies: Vec<&PathBuf> = log.records.iter().flat_map(|r| &r.backup_copy).collect();
    assert_eq!(read(copies[0]), "mine");
    assert_eq!(read(copies[1]), "mine too");
    // All in one folder of the profile, with the whole path.
    let home = pc
        .env
        .known_folder(KnownFolder::Home)
        .unwrap()
        .join(OLD_FILES);
    let folder = fs::read_dir(home).unwrap().next().unwrap().unwrap();
    let stamp = folder.file_name().into_string().unwrap();
    assert_eq!(stamp.len(), "20261015-101005".len());
    assert_eq!(
        report.restore_backup_dirs,
        [format!(r"{{HOME}}\{OLD_FILES}\{stamp}")]
    );
    let below = copies[1].strip_prefix(super::super::old_files::plain(
        &folder.path().canonicalize().unwrap(),
    ));
    assert!(below.unwrap().ends_with("Documents/Game/sub/b.txt"));
}

#[test]
fn strategies() {
    for (strategy, old, new, expected) in [
        (S::Skip, "mine", "saved", [1, 0, 0, 2, 1, 0]),
        (S::NewerWins, "saved", "saved", [1, 1, 0, 1, 1, 0]),
    ] {
        let mut pc = Pc::new();
        for name in ["old.txt", "new.txt", "same.txt", "missing.txt"] {
            pc.save(ID, name, "saved");
        }
        pc.put("old.txt", "mine", Duration::days(1));
        pc.put("new.txt", "mine", Duration::days(-1));
        pc.put("same.txt", "saved", Duration::days(1));
        let report = restore(&pc, strategy);
        assert_eq!(counts(&report), expected, "{strategy:?}");
        assert_eq!(read(pc.at("old.txt")), old);
        assert_eq!(read(pc.at("new.txt")), "mine");
        assert_eq!(read(pc.at("missing.txt")), new);
    }
}

#[test]
fn both_files_are_kept_side_by_side() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.entry(ID, "dir", "folder", "");
    pc.put("a.txt", "mine", Duration::ZERO);
    pc.put("folder", "a file", Duration::ZERO);
    let report = restore(&pc, S::Rename);
    assert_eq!(counts(&report), [0, 0, 2, 0, 0, 0]);
    assert_eq!(read(pc.at("a.txt")), "mine");
    assert_eq!(read(pc.at("a (restored).txt")), "saved");
    assert_eq!(read(pc.at("folder")), "a file");
    assert!(pc.at("folder (restored)").is_dir());
    let log = log(&pc, &report);
    let renamed = log
        .records
        .iter()
        .find(|r| r.action == JournalAction::Rename);
    assert!(renamed.unwrap().target.ends_with("a (restored).txt"));
    // Once more brings no more copies.
    let report = restore(&pc, S::Rename);
    assert_eq!(counts(&report), [0, 0, 0, 0, 2, 0]);
}

/// Whatever is damaged, the file of the user stays, and no folder for old files is made.
#[test]
fn damaged_files_change_nothing() {
    let mut pc = Pc::new();
    pc.save(ID, "content.txt", "saved")["blake3"] = json!("00".repeat(32));
    pc.save(ID, "long.txt", "saved")["size"] = json!(4);
    pc.save(ID, "short.txt", "saved")["size"] = json!(6);
    pc.save(ID, "no-hash.txt", "saved")["blake3"] = json!(null);
    pc.entry(ID, "file", "missing.txt", "saved");
    pc.save(ID, "good.txt", "saved");
    for name in [
        "content.txt",
        "long.txt",
        "short.txt",
        "no-hash.txt",
        "missing.txt",
    ] {
        pc.put(name, "mine", Duration::ZERO);
    }
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [1, 0, 0, 0, 0, 5]);
    let expected = [
        Code::Corrupted,
        Code::Corrupted,
        Code::Corrupted,
        Code::Corrupted,
        Code::MissingInArchive,
    ];
    assert_eq!(codes(&report), expected);
    assert_eq!(report.status, RestoreStatus::Finished);
    let reasons = report.not_restored.iter().map(|n| (n.code, n.files));
    let reasons: Vec<_> = reasons.collect();
    assert_eq!(reasons, [(Code::Corrupted, 4), (Code::MissingInArchive, 1)]);
    let target = report.errors[0].target.as_deref();
    assert_eq!(target, Some(r"{DOCUMENTS}\Game\content.txt"));
    assert_eq!(read(pc.at("content.txt")), "mine");
    assert_eq!(read(pc.at("missing.txt")), "mine");
    let home = pc.env.known_folder(KnownFolder::Home).unwrap();
    assert!(!home.join(OLD_FILES).exists());
    let failed = |r: &&JournalRecord| r.status == JournalStatus::Failed;
    let log = log(&pc, &report);
    assert_eq!(log.records.iter().filter(failed).count(), 5);
}

/// The plan knows them already.
#[test]
fn problems_of_the_plan_are_reported() {
    let mut pc = Pc::new();
    pc.save(ID, "bad.txt", "saved")["blake3"] = json!("00".repeat(32));
    pc.save(ID, "good.txt", "saved");
    let backup = pc.open();
    let opts = PlanOptions {
        verify_hashes: true,
        ..Default::default()
    };
    let plan = pc.try_plan(&backup, &opts).unwrap();
    let report = Runner::new(&pc).run(&backup, &plan);
    assert_eq!(counts(&report), [1, 0, 0, 0, 0, 1]);
    assert_eq!(codes(&report), [Code::Corrupted]);
}

/// Two entries bring the same file. Whichever is damaged, the other one is written.
#[test]
fn the_other_entry_replaces_a_damaged_one() {
    for (damaged, old) in [("a.txt", false), ("A.TXT", false), ("a.txt", true)] {
        let mut pc = Pc::new();
        for name in ["a.txt", "A.TXT"] {
            // One folder of the backup cannot have both names on Windows.
            let hash = blake3::hash(b"saved").to_hex().to_string();
            let id = if name == "a.txt" { ID } else { OTHER };
            let content = if name == damaged { "xxxxx" } else { "saved" };
            pc.save(id, name, content)["blake3"] = json!(hash);
        }
        pc.finding(OTHER, r"{DOCUMENTS}\Game");
        if old {
            pc.put("a.txt", "mine", Duration::ZERO);
        }
        if cfg!(not(windows)) {
            // The names lead to two files there.
            continue;
        }
        let report = restore(&pc, S::Overwrite);
        assert_eq!(read(pc.at("a.txt")), "saved", "{damaged} {old}");
        let good = report.files.created + report.files.overwritten;
        assert_eq!(good, 1, "{report:#?}");
        // The damaged one is found out only if it was tried.
        assert_eq!(report.files.failed + report.files.identical, 1);
    }
}

/// Three entries for one place: the second is kept beside, and so is the third, with the same
/// content.
#[test]
fn a_damaged_copy_beside_is_replaced_too() {
    for second_is_damaged in [false, true] {
        let mut pc = Pc::new();
        const THIRD: &str = "1111111111111111";
        let content = if second_is_damaged { "xxxxx" } else { "other" };
        pc.save(ID, "a.txt", "first");
        pc.save(OTHER, "a.txt", content)["blake3"] =
            json!(blake3::hash(b"other").to_hex().to_string());
        pc.save(THIRD, "a.txt", "other");
        pc.finding(OTHER, r"{DOCUMENTS}\Game");
        pc.finding(THIRD, r"{DOCUMENTS}\Game");
        let report = restore(&pc, S::Overwrite);
        assert_eq!(read(pc.at("a.txt")), "first");
        assert_eq!(read(pc.at("a (restored).txt")), "other");
        assert!(!pc.at("a (restored 2).txt").exists());
        let (identical, failed) = (!second_is_damaged, second_is_damaged);
        assert_eq!(
            counts(&report),
            [1, 0, 1, 0, identical.into(), failed.into()]
        );
    }
}

#[test]
fn links_are_only_listed() {
    let mut pc = Pc::new();
    pc.entry(ID, "symlink", "link", "")["link_target"] = json!(r"{HOME}\elsewhere");
    let report = restore(&pc, S::Overwrite);
    assert_eq!(counts(&report), [0; 6]);
    assert_eq!(report.files.links, 1);
    assert_eq!(report.links[0].target, r"{DOCUMENTS}\Game\link");
    let link_target = report.links[0].link_target.as_deref();
    assert_eq!(link_target, Some(r"{HOME}\elsewhere"));
    assert!(!pc.at("").exists());
}

/// A forged manifest may have any time.
#[test]
fn impossible_times_do_no_harm() {
    let mut pc = Pc::new();
    for (name, time) in [
        ("a", "0000-01-01T00:00:00Z"),
        ("b", "9999-12-31T23:59:59Z"),
        ("c", "1601-01-01T00:00:00Z"),
        ("d", "1969-12-31T23:59:59.5Z"),
    ] {
        let entry = pc.save(ID, name, name);
        entry["mtime"] = json!(time);
        entry["ctime"] = json!(time);
    }
    let report = restore(&pc, S::Skip);
    assert_eq!(counts(&report), [4, 0, 0, 0, 0, 0]);
    let modified = fs::metadata(pc.at("d")).unwrap().modified().unwrap();
    let expected = time::macros::datetime!(1969-12-31 23:59:59.5 UTC);
    assert_eq!(OffsetDateTime::from(modified), expected);
}

/// Files with the name of the temporary one belong to somebody else.
#[test]
fn foreign_temporary_files_stay() {
    let mut pc = Pc::new();
    let long = "n".repeat(255);
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, &long, "saved");
    pc.put("a.txt.sk-tmp", "mine", Duration::ZERO);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Skip)).unwrap();
    let temps = RefCell::new(Vec::new());
    let mut runner = Runner::new(&pc);
    let note = |from: &Path, _: &Path| {
        let name = from.file_name().unwrap().to_string_lossy().into_owned();
        temps.borrow_mut().push(name);
        Ok(())
    };
    runner.before_move = &note;
    let report = runner.run(&backup, &plan);
    assert_eq!(counts(&report), [2, 0, 0, 0, 0, 0]);
    assert_eq!(read(pc.at("a.txt.sk-tmp")), "mine");
    assert_eq!(read(pc.at(&long)), "saved");
    let temps = temps.into_inner();
    let short = format!("{}.sk-tmp", report.restore_id.simple());
    assert_eq!(temps, ["a.txt.sk-tmp2".to_owned(), short]);
    let log = log(&pc, &report);
    let temp = log.records.iter().find_map(|r| r.temp.as_ref()).unwrap();
    assert!(temp.ends_with("a.txt.sk-tmp2"));
}

#[test]
fn progress_reaches_its_end() {
    let mut pc = Pc::new();
    pc.save(ID, "big", &"x".repeat(9 << 20));
    pc.save(ID, "bad", "saved")["blake3"] = json!("00".repeat(32));
    pc.save(ID, "there", "saved");
    pc.put("there", "mine", Duration::ZERO);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Skip)).unwrap();
    let runner = Runner::new(&pc);
    runner.run(&backup, &plan);
    let mut events = runner.events.take().unwrap();
    let phase = RestorePhase::Files;
    let first = events.try_recv().unwrap();
    assert_eq!(first, Event::RestorePhaseStarted { phase });
    let mut seen = Vec::new();
    while let Ok(Event::BackupProgress {
        bytes_done,
        bytes_total,
        files_done,
        files_total,
        ..
    }) = events.try_recv()
    {
        assert_eq!((bytes_total, files_total), ((9 << 20) + 5, 2));
        seen.push((bytes_done, files_done));
    }
    assert_eq!(seen.len(), 3, "{seen:?}");
    assert!(seen[0].0 >= 8 << 20 && seen[0].1 == 0);
    assert_eq!(seen[1..], [(9 << 20, 1), ((9 << 20) + 5, 2)]);
}

/// Prints the time for 1000 new and as many replaced files:
/// `cargo test -p sk-restore --release -- --ignored --nocapture speed_of_an_apply`.
#[test]
#[ignore = "prints a time, checks nothing"]
fn speed_of_an_apply() {
    let mut pc = Pc::new();
    for file in 0..1000 {
        pc.save(ID, &format!("{}/{file}.txt", file / 50), &"x".repeat(5000));
    }
    let backup = pc.open();
    for name in ["new", "identical", "replaced"] {
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let start = std::time::Instant::now();
        let report = Runner::new(&pc).run(&backup, &plan);
        println!("{name}: {:?} {:?}", start.elapsed(), counts(&report));
        if name == "identical" {
            for file in 0..1000 {
                fs::write(pc.at(&format!("{}/{file}.txt", file / 50)), "mine").unwrap();
            }
        }
    }
}
