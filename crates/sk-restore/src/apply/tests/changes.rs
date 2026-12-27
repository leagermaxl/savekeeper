//! What was changed between the plan and the writing (SPEC-13 §5).

use super::*;

/// The plan is made for `before`, and then the disk is as `after` leaves it.
fn change(strategy: S, before: &dyn Fn(&Pc), after: &dyn Fn(&Pc)) -> (Pc, RestoreReport) {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    before(&pc);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(strategy)).unwrap();
    after(&pc);
    let report = Runner::new(&pc).run(&backup, &plan);
    check_no_temp_files(&pc);
    (pc, report)
}

fn nothing(_: &Pc) {}

fn mine(pc: &Pc) {
    pc.put("a.txt", "mine", Duration::ZERO);
}

fn remove(pc: &Pc) {
    fs::rename(pc.at("a.txt"), pc.at("moved.txt")).unwrap();
}

#[test]
fn a_new_file_is_a_conflict() {
    let (pc, report) = change(S::Skip, &nothing, &mine);
    assert_eq!(counts(&report), [0, 0, 0, 1, 0, 0]);
    assert_eq!(read(pc.at("a.txt")), "mine");

    let (pc, report) = change(S::Overwrite, &nothing, &mine);
    assert_eq!(counts(&report), [0, 1, 0, 0, 0, 0]);
    assert_eq!(read(pc.at("a.txt")), "saved");
    assert!(is_findable(&pc, "a.txt", "mine", &log(&pc, &report)));

    let (pc, report) = change(S::Rename, &nothing, &mine);
    assert_eq!(counts(&report), [0, 0, 1, 0, 0, 0]);
    assert_eq!(read(pc.at("a.txt")), "mine");
    assert_eq!(read(pc.at("a (restored).txt")), "saved");

    // As new as the saved one: it stays.
    let (pc, report) = change(S::NewerWins, &nothing, &mine);
    assert_eq!(counts(&report), [0, 0, 0, 1, 0, 0]);
    assert_eq!(read(pc.at("a.txt")), "mine");
}

#[test]
fn a_file_that_is_gone_is_written() {
    let same = |pc: &Pc| drop(pc.put("a.txt", "saved", Duration::ZERO));
    for (strategy, before) in [
        (S::Skip, &mine as &dyn Fn(&Pc)),
        (S::Overwrite, &mine),
        (S::Rename, &mine),
        (S::Skip, &same),
    ] {
        let (pc, report) = change(strategy, before, &remove);
        assert_eq!(counts(&report), [1, 0, 0, 0, 0, 0], "{strategy:?}");
        assert_eq!(read(pc.at("a.txt")), "saved");
    }
}

#[test]
fn an_identical_file_that_has_changed_is_a_conflict() {
    let same = |pc: &Pc| drop(pc.put("a.txt", "saved", Duration::ZERO));
    // The same size, but another time.
    let edit = |pc: &Pc| drop(pc.put("a.txt", "mine!", Duration::days(1)));
    let (pc, report) = change(S::NewerWins, &same, &edit);
    assert_eq!(counts(&report), [0, 1, 0, 0, 0, 0]);
    assert!(is_findable(&pc, "a.txt", "mine!", &log(&pc, &report)));
    let (pc, report) = change(S::Skip, &same, &edit);
    assert_eq!(counts(&report), [0, 0, 0, 1, 0, 0]);
    assert_eq!(read(pc.at("a.txt")), "mine!");
}

#[test]
fn a_planned_name_that_is_taken_is_not_used() {
    let taken = |pc: &Pc| drop(pc.put("a (restored).txt", "mine too", Duration::ZERO));
    let (pc, report) = change(S::Rename, &mine, &taken);
    assert_eq!(counts(&report), [0, 0, 1, 0, 0, 0]);
    assert_eq!(read(pc.at("a (restored).txt")), "mine too");
    assert_eq!(read(pc.at("a (restored 2).txt")), "saved");
}

#[test]
fn a_folder_or_a_file_above_is_not_replaced() {
    let folder = |pc: &Pc| fs::create_dir_all(pc.at("a.txt")).unwrap();
    let (pc, report) = change(S::Overwrite, &nothing, &folder);
    assert_eq!(counts(&report), [0, 0, 0, 1, 0, 0]);
    assert!(pc.at("a.txt").is_dir());
    let file = |pc: &Pc| fs::write(pc.at(""), "a file").unwrap();
    let (pc, report) = change(S::Overwrite, &nothing, &file);
    assert_eq!(counts(&report), [0, 0, 0, 1, 0, 0]);
    assert_eq!(read(pc.at("")), "a file");
}

/// The file appears at the last moment, after the content was copied.
#[test]
fn a_file_that_appears_during_the_writing_is_kept() {
    for (strategy, expected) in [
        (S::Skip, [0, 0, 0, 1, 0, 0]),
        (S::Overwrite, [0, 1, 0, 0, 0, 0]),
        (S::Rename, [0, 0, 1, 0, 0, 0]),
    ] {
        let mut pc = Pc::new();
        pc.save(ID, "a.txt", "saved");
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(strategy)).unwrap();
        let moves = Cell::new(0);
        let appear = |_: &Path, _: &Path| {
            if moves.replace(moves.get() + 1) == 0 {
                mine(&pc);
            }
            Ok(())
        };
        let mut runner = Runner::new(&pc);
        runner.before_move = &appear;
        let report = runner.run(&backup, &plan);
        check_no_temp_files(&pc);
        assert_eq!(counts(&report), expected, "{strategy:?}");
        assert!(is_findable(&pc, "a.txt", "mine", &log(&pc, &report)));
    }
}

/// The old file is away, and somebody writes a new one to its place: both are kept.
#[test]
fn a_file_that_takes_the_free_place_is_kept() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    mine(&pc);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    let moves = Cell::new(0);
    let appear = |_: &Path, _: &Path| {
        if moves.replace(moves.get() + 1) == 1 {
            fs::write(pc.at("a.txt"), "new").unwrap();
        }
        Ok(())
    };
    let mut runner = Runner::new(&pc);
    runner.before_move = &appear;
    let report = runner.run(&backup, &plan);
    check_no_temp_files(&pc);
    assert_eq!(codes(&report), [Code::OldFileMoved]);
    assert_eq!(read(pc.at("a.txt")), "new");
    let log = log(&pc, &report);
    assert!(is_findable(&pc, "a.txt", "mine", &log));
    assert_eq!(log.records[0].status, JournalStatus::Pending);
}
