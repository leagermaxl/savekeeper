//! What is already there, and the strategies.

use super::*;
use ConflictKind::{Identical, TargetNewer, TargetOlder, TypeMismatch};
use ConflictStrategy as S;
use FileAction::{Create, Overwrite, Skip, SkipIdentical};

/// Every kind of a place, in the order of `kinds` in the test below.
fn all_kinds() -> Pc {
    let mut pc = Pc::new();
    for name in ["new", "same", "older", "newer", "changed", "folder", "link"] {
        pc.save(ID, &format!("{name}.txt"), "saved");
    }
    pc.put("same.txt", "saved", Duration::days(1));
    pc.put("older.txt", "other content", Duration::days(1));
    pc.put("newer.txt", "other content", Duration::days(-1));
    // The size is the same, only the hash tells the difference.
    pc.put("changed.txt", "SAVED", Duration::days(1));
    fs::create_dir(pc.at("folder.txt")).unwrap();
    fs::create_dir(pc.dir.path().join("elsewhere")).unwrap();
    link_folder(&pc.at("link.txt"), &pc.dir.path().join("elsewhere"));
    pc
}

#[test]
fn every_strategy() {
    let pc = all_kinds();
    let renamed = |name: &str| FileAction::Rename(pc.at(&format!("{name} (restored).txt")));
    let expected = [
        (S::Skip, [Skip, Skip, Skip, Skip, Skip]),
        (S::Overwrite, [Overwrite, Overwrite, Overwrite, Skip, Skip]),
        (S::NewerWins, [Overwrite, Skip, Overwrite, Skip, Skip]),
        (
            S::Rename,
            ["older", "newer", "changed", "folder", "link"].map(renamed),
        ),
    ];
    for (strategy, rest) in expected {
        let plan = pc.plan(strategy);
        assert_eq!(
            kinds(&plan),
            [
                None,
                Some(Identical),
                Some(TargetOlder),
                Some(TargetNewer),
                Some(TargetOlder),
                Some(TypeMismatch),
                Some(TypeMismatch)
            ]
        );
        let mut all = vec![Create, SkipIdentical];
        all.extend(rest);
        assert_eq!(actions(&plan), all, "{strategy:?}");
        assert_eq!(plan.findings[0].strategy, strategy);
        let summary = plan.findings[0].actions;
        let numbers = [
            summary.create,
            summary.overwrite,
            summary.rename,
            summary.skip,
            summary.identical,
        ];
        assert_eq!(numbers.iter().map(|count| count.files).sum::<u64>(), 7);
        assert_eq!(numbers.iter().map(|count| count.bytes).sum::<u64>(), 35);
        assert_eq!(plan.totals.actions, summary);
        assert_eq!(plan.totals.findings, 1);
    }
}

#[test]
fn conflicts_have_both_times() {
    let pc = all_kinds();
    let plan = pc.plan(S::Skip);
    let conflicts = &plan.findings[0].conflicts;
    // What needs a decision comes before what is already there.
    assert_eq!(conflicts.last().unwrap().kind, Identical);
    assert_eq!(
        conflicts[0],
        Conflict {
            entry: format!("files/{ID}/older.txt"),
            target: pc.at("older.txt"),
            kind: TargetOlder,
            resolution: Skip,
            saved_mtime: Some(SAVED),
            existing_mtime: Some(SAVED - Duration::days(1)),
        }
    );
}

/// FAT keeps every second second, so a file restored to a stick is not older or newer.
#[test]
fn times_are_compared_as_fat_keeps_them() {
    let mut pc = Pc::new();
    pc.save(ID, "a", "saved");
    let file = pc.put("a", "other", Duration::ZERO);
    for (age, kind) in [(2, TargetNewer), (0, TargetNewer), (3, TargetOlder)] {
        file.set_time(SAVED - Duration::seconds(age));
        assert_eq!(kinds(&pc.plan(S::NewerWins)), [Some(kind)], "{age}");
    }
    // Without a saved time nothing says that the file here is older.
    pc.manifest["entries"][0]["mtime"] = Value::Null;
    assert_eq!(actions(&pc.plan(S::NewerWins)), [Skip]);
}

#[test]
fn times_that_time_cannot_hold_are_unknown() {
    let mut pc = Pc::new();
    pc.save(ID, "a", "saved");
    let file = pc.put("a", "saved", Duration::ZERO);
    let far = std::time::UNIX_EPOCH + std::time::Duration::from_secs(300_000_000_000);
    let handle = fs::File::options().write(true).open(&file.path).unwrap();
    // Not every file system has the year 11476.
    if handle.set_modified(far).is_ok() {
        assert_eq!(kinds(&pc.plan(S::Skip)), [Some(Identical)]);
    }
}

#[test]
fn read_only_files_are_like_others() {
    let mut pc = Pc::new();
    pc.save(ID, "a", "saved");
    let file = pc.put("a", "other content", Duration::days(1));
    sk_core::fs::set_attributes(&file.path, 1).unwrap();
    let plan = pc.plan(S::Overwrite);
    sk_core::fs::set_attributes(&file.path, 0).unwrap();
    assert_eq!(actions(&plan), [Overwrite]);
}

/// The content cannot be compared, so it does not count as the same.
#[cfg(windows)]
#[test]
fn unreadable_files_are_conflicts() {
    use std::os::windows::fs::OpenOptionsExt;
    const OFFLINE: u32 = 0x1000;

    let mut pc = Pc::new();
    pc.save(ID, "cloud", "saved");
    pc.save(ID, "locked", "saved");
    let cloud = pc.put("cloud", "saved", Duration::days(1));
    let locked = pc.put("locked", "saved", Duration::days(1));
    sk_core::fs::set_attributes(&cloud.path, OFFLINE).unwrap();
    let mut options = fs::File::options();
    let lock = options.read(true).share_mode(0).open(&locked.path).unwrap();
    assert_eq!(
        kinds(&pc.plan(S::Skip)),
        [Some(TargetOlder), Some(TargetOlder)]
    );
    drop(lock);
    sk_core::fs::set_attributes(&cloud.path, 0).unwrap();
    assert_eq!(kinds(&pc.plan(S::Skip)), [Some(Identical), Some(Identical)]);
}

#[test]
fn empty_folders_and_links() {
    let mut pc = Pc::new();
    for name in ["new", "here", "linked", "file"] {
        pc.entry(ID, "dir", name, "");
    }
    pc.entry(ID, "symlink", "link", "");
    fs::create_dir_all(pc.at("here")).unwrap();
    link_folder(&pc.at("linked"), &pc.at("here"));
    pc.put("file", "a file", Duration::ZERO);
    let plan = pc.plan(S::Overwrite);
    assert_eq!(
        actions(&plan),
        [Create, SkipIdentical, SkipIdentical, Skip],
        "a file is not replaced by a folder"
    );
    assert_eq!(plan.findings[0].actions.links, 1);
    let renamed = FileAction::Rename(pc.at("file (restored)"));
    assert_eq!(actions(&pc.plan(S::Rename))[3], renamed);
}

/// The folder cannot be created, whatever the name of the file is.
#[test]
fn a_file_in_the_place_of_a_folder() {
    let mut pc = Pc::new();
    pc.save(ID, "sub/deep/a", "saved");
    pc.save(ID, "b", "saved");
    pc.put("sub", "a file", Duration::ZERO);
    for strategy in [S::Skip, S::Overwrite, S::Rename, S::NewerWins] {
        let plan = pc.plan(strategy);
        assert_eq!(kinds(&plan), [Some(TypeMismatch), None]);
        assert_eq!(actions(&plan), [Skip, Create]);
    }
}

/// A folder with many files is listed, one with a few is not: the result is the same.
#[test]
fn listed_folders() {
    let mut pc = Pc::new();
    for i in 0..20 {
        pc.save(ID, &format!("Sub/File{i}.TXT"), "saved");
    }
    pc.save(ID, "Sub/folder", "saved");
    pc.put("Sub/file3.txt", "saved", Duration::ZERO);
    pc.put("Sub/other.txt", "saved", Duration::ZERO);
    fs::create_dir(pc.at("Sub/folder")).unwrap();
    let plan = pc.plan(S::Skip);
    let kinds = kinds(&plan);
    if cfg!(windows) {
        assert_eq!(kinds[3], Some(Identical));
    }
    assert_eq!(kinds[20], Some(TypeMismatch));
    assert_eq!(plan.findings[0].actions.create.files, 19);
}

#[test]
fn a_plan_has_the_first_conflicts() {
    let mut pc = Pc::new();
    for i in 0..230 {
        pc.save(ID, &format!("{i}"), "saved");
        pc.put(&format!("{i}"), "other content", Duration::ZERO);
    }
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &PlanOptions::default()).unwrap();
    let shown = &plan.findings[0].conflicts;
    assert_eq!(shown.len(), PlannedFinding::SHOWN);
    let all: Vec<Conflict> = plan.plan_conflicts(&backup, &id(ID)).collect();
    assert_eq!(all.len(), 230);
    assert_eq!(all[..200], shown[..]);
    let page: Vec<_> = plan.plan_conflicts(&backup, &id(ID)).skip(220).collect();
    assert_eq!(page, all[220..]);
    assert_eq!(plan.plan_conflicts(&backup, &id(OTHER)).count(), 0);
}

/// Another strategy needs another plan, but not the same reading again.
#[test]
fn unchanged_files_are_read_once() {
    let mut pc = Pc::new();
    pc.save(ID, "a", "saved");
    let file = pc.put("a", "saved", Duration::ZERO);
    let backup = pc.open();
    let kind = || kinds(&pc.try_plan(&backup, &PlanOptions::default()).unwrap());
    assert_eq!(kind(), [Some(Identical)]);
    fs::write(&file.path, "SAVED").unwrap();
    file.set_time(SAVED);
    assert_eq!(kind(), [Some(Identical)], "size and time did not change");
    file.set_time(SAVED + Duration::seconds(1));
    assert_eq!(kind(), [Some(TargetNewer)]);
}
