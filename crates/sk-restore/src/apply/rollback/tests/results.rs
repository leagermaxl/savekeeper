//! Whose restore it is, and what later calls and the UI get to know.

use super::*;

/// Without a SID the names of the computer and the user are compared.
#[test]
fn the_owner_is_known_without_a_sid() {
    type Change = fn(&mut Pc);
    let same: Change = |_| {};
    let no_sid: Change = |pc| pc.env.user_sid = None;
    let sid: Change = |pc| pc.env.user_sid = Some("S-1-5-21-1-2-3-1001".to_owned());
    let other_sid: Change = |pc| pc.env.user_sid = Some("S-1-5-21-1-2-3-1002".to_owned());
    let computer: Change = |pc| pc.env.machine_name = "ANOTHER".to_owned();
    let user: Change = |pc| pc.env.user_name = "another".to_owned();
    for (before, after, is_refused) in [
        (no_sid, same, false),
        (no_sid, sid, false),
        (sid, no_sid, false),
        (no_sid, computer, true),
        (no_sid, user, true),
        (sid, computer, true),
        (sid, other_sid, true),
        // The user got another name, but the SID is the same.
        (sid, user, false),
    ] {
        let mut pc = mixed();
        before(&mut pc);
        let report = restore(&pc, S::Overwrite);
        assert_eq!(report.owner.is_some(), pc.env.user_sid.is_some());
        let log = log(&pc, &report);
        after(&mut pc);
        let restored = state(&pc);
        let result = Undo::new(&pc).try_run(&log);
        let refused = matches!(result, Err(RestoreError::OtherComputer));
        assert_eq!(refused, is_refused);
        assert_eq!(state(&pc) == restored, is_refused);
    }
    // A name that is not known is not the same as another one.
    let no_computer: Change = |pc| pc.env.machine_name = String::new();
    let no_user: Change = |pc| pc.env.user_name = String::new();
    for no_name in [no_computer, no_user] {
        let mut pc = mixed();
        no_sid(&mut pc);
        no_name(&mut pc);
        let report = restore(&pc, S::Overwrite);
        assert_eq!(report.owner_names, None);
        let result = Undo::new(&pc).try_run(&log(&pc, &report));
        assert!(matches!(result, Err(RestoreError::OtherComputer)));
    }
    // The report is without it.
    let mut pc = mixed();
    no_sid(&mut pc);
    let report = restore(&pc, S::Overwrite);
    let mut log = log(&pc, &report);
    log.report.owner_names = None;
    let result = Undo::new(&pc).try_run(&log);
    assert!(matches!(result, Err(RestoreError::OtherComputer)));
}

/// The files that an earlier run has kept are in every later result.
#[test]
fn kept_files_are_not_forgotten() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    fs::write(pc.at("new.txt"), "changed").unwrap();
    let mut failing = Undo::new(&pc);
    failing.on_remove = &|_, path| match path.ends_with("a.txt") {
        true => Err(io::Error::other("no")),
        false => Ok(()),
    };
    let first = failing.run(&log(&pc, &report));
    assert_eq!(numbers(&first), [1, 1, 1, 1]);
    let stopped = Undo::new(&pc);
    stopped.cancel.cancel();
    let result = stopped.run(&log(&pc, &report));
    assert_eq!(result.status, RollbackStatus::Cancelled);
    assert_eq!(numbers(&result), [1, 1, 1, 0]);
    assert_eq!(result.kept_changed, first.kept_changed);
    let summary = log(&pc, &report).report.rollback.unwrap();
    assert_eq!(summary.kept_changed, 1);
    // The user has put the restored content back: it is not a changed file any more.
    fs::write(pc.at("new.txt"), "saved new").unwrap();
    assert_eq!(numbers(&undo(&pc, &report)), ALL_UNDONE);
}

/// The real tools flush: without that a power loss could take an old file. Windows refuses to
/// flush a file that is open only for reading, and that shows the call.
#[cfg(windows)]
#[test]
fn the_real_tools_flush() {
    let pc = mixed();
    let file = File::open(pc.at("a.txt")).unwrap();
    assert!((super::super::TOOLS.sync)(&file).is_err());
    assert!((super::super::super::TOOLS.sync)(&file).is_err());
    let path = pc.dir.path().join("journal");
    (super::super::super::TOOLS.create_journal)(&path)
        .unwrap()
        .sync()
        .unwrap();
}

/// Reports from before the field `rollback` can be read.
#[test]
fn the_state_is_in_the_report() {
    let pc = mixed();
    let report = restore(&pc, S::Overwrite);
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json.get("rollback"), None);
    undo(&pc, &report);
    let json = serde_json::to_value(log(&pc, &report).report).unwrap();
    assert_eq!(json["rollback"]["status"], "finished");
    assert_eq!(json["status"], "finished");
}
