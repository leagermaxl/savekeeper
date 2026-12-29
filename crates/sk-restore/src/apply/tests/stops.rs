//! What ends a restore early, and what keeps files from being restored.

use super::*;

fn three_files() -> Pc {
    let mut pc = Pc::new();
    for name in ["a.txt", "b.txt", "c.txt"] {
        pc.save(ID, name, "saved");
    }
    pc.put("b.txt", "mine", Duration::ZERO);
    pc
}

/// The user stops the restore before each move of a file.
#[test]
fn a_cancelled_restore_is_consistent() {
    for (stop_at, expected) in [(0, [1, 0]), (1, [1, 1]), (2, [1, 1]), (3, [2, 1])] {
        let pc = three_files();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let moves = Cell::new(0);
        let cancel = CancellationToken::new();
        let stop = |_: &Path, _: &Path| {
            if moves.replace(moves.get() + 1) == stop_at {
                cancel.cancel();
            }
            Ok(())
        };
        let mut runner = Runner::new(&pc);
        runner.cancel = cancel.clone();
        runner.before_move = &stop;
        let report = runner.run(&backup, &plan);
        check_no_temp_files(&pc);
        // A file that was started is finished: its content is there already.
        assert_eq!([report.files.created, report.files.overwritten], expected);
        let is_last = stop_at == 3;
        let status = match is_last {
            true => RestoreStatus::Finished,
            false => RestoreStatus::Cancelled,
        };
        assert_eq!(report.status, status);
        assert_eq!(report.interrupted_by, None);
        // What was not reached is in the report too, but no file was a failure.
        let left = 3 - expected[0] - expected[1];
        let missing = [(id(ID), Code::Cancelled, left)];
        assert_eq!(not_restored(&report), missing[..usize::from(left > 0)]);
        assert_eq!(report.files.failed, 0);
        let log = log(&pc, &report);
        assert!(log.records.iter().all(|r| r.status == JournalStatus::Done));
        assert!(is_findable(&pc, "b.txt", "mine", &log));
    }
}

/// While the old file is held by somebody.
#[test]
fn a_cancelled_wait_changes_nothing() {
    let pc = three_files();
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    let cancel = CancellationToken::new();
    let locked = |from: &Path, _: &Path| {
        if from.ends_with("b.txt") {
            cancel.cancel();
            return Err(io::Error::from_raw_os_error(32));
        }
        Ok(())
    };
    let mut runner = Runner::new(&pc);
    runner.cancel = cancel.clone();
    runner.before_move = &locked;
    let report = runner.run(&backup, &plan);
    check_no_temp_files(&pc);
    assert_eq!(read(pc.at("b.txt")), "mine");
    assert_eq!(report.status, RestoreStatus::Cancelled);
    if cfg!(windows) {
        assert_eq!(counts(&report), [1, 0, 0, 0, 0, 0]);
        let last = log(&pc, &report).records.pop().unwrap();
        assert_eq!((last.status, last.code), (JournalStatus::Failed, None));
    }
}

/// The drive with the backup is unplugged.
#[test]
fn a_backup_that_is_gone_ends_the_restore() {
    let pc = three_files();
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    let unplug = |_: &Path, to: &Path| {
        if to.ends_with("a.txt") {
            fs::rename(pc.backup(), pc.dir.path().join("unplugged")).unwrap();
        }
        Ok(())
    };
    let mut runner = Runner::new(&pc);
    runner.before_move = &unplug;
    let report = runner.run(&backup, &plan);
    check_no_temp_files(&pc);
    assert_eq!(report.status, RestoreStatus::Interrupted);
    assert_eq!(report.steps.files, StepStatus::Failed);
    let error = report.interrupted_by.clone().unwrap();
    assert_eq!(error.code, Code::BackupUnavailable);
    // What was restored stays; nothing is called damaged.
    assert_eq!(counts(&report), [1, 0, 0, 0, 0, 0]);
    let missing = [(id(ID), Code::BackupUnavailable, 2)];
    assert_eq!(not_restored(&report), missing);
    assert_eq!(read(pc.at("b.txt")), "mine");
    assert_eq!(log(&pc, &report).report, report);
}

/// After a stop: planned skips are nothing that is missing, and a file the plan could not
/// restore anyway keeps its own reason.
#[test]
fn files_that_were_not_reached_have_a_reason() {
    let mut pc = three_files();
    pc.save(ID, "same.txt", "saved");
    pc.save(ID, "damaged.txt", "saved")["blake3"] = json!("00".repeat(32));
    pc.put("same.txt", "saved", Duration::ZERO);
    let backup = pc.open();
    let mut opts = options(S::Skip);
    opts.verify_hashes = true;
    let plan = pc.try_plan(&backup, &opts).unwrap();
    let runner = Runner::new(&pc);
    runner.cancel.cancel();
    let report = runner.run(&backup, &plan);
    assert_eq!(counts(&report), [0; 6]);
    let expected = [(id(ID), Code::Corrupted, 1), (id(ID), Code::Cancelled, 2)];
    assert_eq!(not_restored(&report), expected);
}

/// Findings that the plan gives up are in the report of a restore that has finished.
#[test]
fn findings_without_a_place_are_not_restored() {
    const NOWHERE: &str = "5c1e0a9d3b2f7e61";
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(OTHER, "b.txt", "saved");
    pc.save(OTHER, "sub/c.txt", "saved");
    pc.entry(OTHER, "symlink", "link", "");
    pc.save(NOWHERE, "d.txt", "saved");
    pc.finding(OTHER, r"{WINDIR}\Game");
    pc.finding(NOWHERE, r"{DRIVE:Q}\Game");
    let report = restore(&pc, S::Skip);
    assert_eq!(report.status, RestoreStatus::Finished);
    assert_eq!(counts(&report), [1, 0, 0, 0, 0, 0]);
    let expected = [
        (id(NOWHERE), Code::Unresolved, 1),
        (id(OTHER), Code::ProtectedLocation, 2),
    ];
    assert_eq!(not_restored(&report), expected);
    assert_eq!(log(&pc, &report).report, report);
}

fn disk_full() -> io::Error {
    io::ErrorKind::StorageFull.into()
}

/// The disk gets full in the middle of a content.
#[test]
fn a_disk_that_gets_full_ends_the_writing() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, "b.txt", &"x".repeat(300_000));
    pc.save(ID, "c.txt", "saved");
    pc.put("b.txt", "mine", Duration::ZERO);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    let writes = Cell::new(0);
    // The first file, a part of the second one, and no more.
    let write = || match writes.replace(writes.get() + 1) {
        2 => Err(disk_full()),
        _ => Ok(()),
    };
    let mut runner = Runner::new(&pc);
    runner.before_write = &write;
    let report = runner.run(&backup, &plan);
    check_no_temp_files(&pc);
    assert_eq!(report.status, RestoreStatus::Finished);
    assert_eq!(counts(&report), [1, 0, 0, 0, 0, 2]);
    assert_eq!(codes(&report), [Code::InsufficientSpace; 2]);
    assert_eq!(writes.get(), 3, "the third file was not tried");
    assert_eq!(read(pc.at("b.txt")), "mine");
    assert!(!pc.at("c.txt").exists());
}

/// There is no space for a folder of the old files: any of the ones that are created.
#[test]
fn a_full_disk_keeps_the_old_file() {
    for full_at in [0, 1, 2, 5] {
        let pc = three_files();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let folders = Cell::new(0);
        let create = |_: &Path| match folders.replace(folders.get() + 1) {
            n if n == full_at => Err(disk_full()),
            _ => Ok(()),
        };
        let mut runner = Runner::new(&pc);
        runner.before_dir = &create;
        let report = runner.run(&backup, &plan);
        check_no_temp_files(&pc);
        // `c.txt` is not tried any more.
        assert_eq!(counts(&report), [1, 0, 0, 0, 0, 2], "{full_at}");
        assert_eq!(codes(&report), [Code::InsufficientSpace; 2]);
        assert_eq!(read(pc.at("b.txt")), "mine");
    }
}

/// FR-13-14: the program would replace its files when it ends.
#[test]
fn files_of_a_running_program_wait() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, "same.txt", "saved");
    pc.save(OTHER, "b.txt", "saved");
    pc.manifest["findings"][0]["app"] = json!({
        "id": "game", "name": "Game", "kind": "game", "source_ids": {}, "installed": true,
        "process_names": ["Game.exe", "other.exe"]
    });
    pc.finding(OTHER, r"{DOCUMENTS}\Game");
    pc.put("same.txt", "saved", Duration::ZERO);
    pc.env.running_processes = vec!["game.exe".to_owned()];
    let report = restore(&pc, S::Skip);
    assert_eq!(counts(&report), [1, 0, 0, 0, 1, 1]);
    assert!(!pc.at("a.txt").exists());
    let waiting = &report.not_restored[0];
    assert_eq!((waiting.code, waiting.files), (Code::AppRunning, 1));
    assert_eq!(waiting.processes, ["game.exe"]);
}

/// The data folder cannot be written: nothing is started.
#[test]
fn without_a_data_folder_nothing_is_changed() {
    let pc = three_files();
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    fs::write(data_dir(&pc), "a file").unwrap();
    let (events, _receiver) = unbounded_channel();
    let ctx = RestoreContext {
        env: &pc.env,
        data_dir: &data_dir(&pc),
        elevation: &MockBroker::new(),
        retry_locked: RetryPolicy::default(),
        events,
        cancel: CancellationToken::new(),
    };
    let tools = Tools {
        volume_of: &sk_core::fs::volume_info,
        rename: &|_, _| panic!("a move"),
        create_journal: &create_file,
        create_dir: &|_| panic!("a folder"),
        sync: &|_| Ok(()),
        write: &|_, _| panic!("a content"),
        registry: &NoRegistry,
        system: &NoSystem,
    };
    let steps = ApplySteps {
        files: true,
        ..Default::default()
    };
    let result = Run::start(&backup, &plan, steps, &ctx, &tools).map(|_| ());
    assert!(matches!(result, Err(RestoreError::Journal { .. })));
    assert!(!pc.at("a.txt").exists());
}
