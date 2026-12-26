//! Free names, and entries of a backup that have the same place.

use super::*;
use std::ffi::OsStr;
use ConflictKind::{Identical, TargetNewer, TypeMismatch};
use ConflictStrategy as S;
use FileAction::{Create, Rename, SkipIdentical};

#[test]
fn names() {
    for (name, number, is_dir, expected) in [
        ("save.dat", 1, false, "save (restored).dat"),
        ("save.dat", 2, false, "save (restored 2).dat"),
        ("a.tar.gz", 1, false, "a.tar (restored).gz"),
        (".gitconfig", 1, false, ".gitconfig (restored)"),
        ("name", 1, false, "name (restored)"),
        ("v1.2", 1, true, "v1.2 (restored)"),
    ] {
        assert_eq!(restored_name(OsStr::new(name), number, is_dir), expected);
    }
    // Two UTF-16 units per character, and an extension that leaves no room.
    let wide = format!("{}.dat", "😀".repeat(125));
    let long = format!("a.{}", "b".repeat(253));
    for (name, end) in [(wide, " (restored).dat"), (long, " (restored)")] {
        let restored = restored_name(OsStr::new(&name), 1, false);
        assert!(restored.ends_with(end), "{restored}");
        assert!((254..=255).contains(&restored.encode_utf16().count()));
    }
}

#[test]
fn a_free_name_is_taken_by_nothing_else() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    // Another saved file, on another place of the list, has the first name …
    pc.save(ID, "A (Restored).txt", "another");
    pc.put("a.txt", "mine", Duration::ZERO);
    // … and a file on the disk the second one.
    pc.put("a (restored 2).txt", "mine", Duration::ZERO);
    let plan = pc.plan(S::Rename);
    let free = Rename(pc.at("a (restored 3).txt"));
    assert_eq!(actions(&plan), [free, Create]);
}

/// Restoring once more makes no more copies.
#[test]
fn a_copy_from_an_earlier_restore_is_enough() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.put("a.txt", "mine", Duration::ZERO);
    pc.put("a (restored).txt", "saved", Duration::ZERO);
    let plan = pc.plan(S::Rename);
    assert_eq!(actions(&plan), [SkipIdentical]);
    assert_eq!(plan.findings[0].conflicts[0].target, pc.at("a.txt"));
}

/// Names that differ in case, and two findings in one chosen folder.
#[test]
fn files_with_one_place_are_all_kept() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{DOCUMENTS}\Other");
    pc.save(ID, "a.txt", "first");
    pc.save(ID, "A.TXT", "second");
    pc.save(ID, "b.txt", "same");
    pc.save(OTHER, "a.txt", "third");
    pc.save(OTHER, "b.txt", "same");
    let mut opts = PlanOptions::default();
    opts.alt_roots.insert(id(OTHER), pc.at(""));
    for strategy in [S::Skip, S::Overwrite, S::NewerWins, S::Rename] {
        opts.default_strategy = strategy;
        let mut plan = pc.plan_with(&opts);
        let second = Rename(pc.at("A (restored).TXT"));
        assert_eq!(actions(&plan), [Create, second, Create], "{strategy:?}");
        assert_eq!(kinds(&plan)[1], Some(TargetNewer));
        plan.findings.remove(0);
        let third = Rename(pc.at("a (restored 2).txt"));
        assert_eq!(actions(&plan), [third, SkipIdentical]);
        assert_eq!(kinds(&plan)[1], Some(Identical));
    }
}

/// The second file is not lost if the first one is there already.
#[test]
fn a_second_file_is_kept_beside_an_identical_one() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "first");
    pc.save(ID, "A.txt", "second");
    pc.put("a.txt", "first", Duration::ZERO);
    let second = Rename(pc.at("A (restored).txt"));
    assert_eq!(actions(&pc.plan(S::Overwrite)), [SkipIdentical, second]);
}

/// Only a forged or a merged backup has them.
#[test]
fn a_file_and_a_folder_with_one_place() {
    let mut pc = Pc::new();
    pc.entry(ID, "file", "x", "a file");
    pc.save(ID, "X/a", "saved");
    pc.entry(ID, "dir", "y", "");
    pc.entry(ID, "file", "Y", "a file");
    let plan = pc.plan(S::Skip);
    let renamed = |name| Rename(pc.at(name));
    assert_eq!(
        actions(&plan),
        [
            renamed("x (restored)"),
            Create,
            Create,
            renamed("Y (restored)")
        ]
    );
    let mismatch = Some(TypeMismatch);
    assert_eq!(kinds(&plan), [mismatch, None, None, mismatch]);
}

/// Two findings have the same file, and another one is in its place.
#[test]
fn equal_files_get_one_name() {
    for (first, second) in [(S::Rename, S::Rename), (S::Rename, S::Overwrite)] {
        let mut pc = Pc::new();
        pc.finding(OTHER, r"{DOCUMENTS}\Game");
        pc.save(ID, "x.txt", "saved");
        pc.save(OTHER, "x.txt", "saved");
        pc.entry(ID, "dir", "y", "");
        pc.entry(OTHER, "dir", "y", "");
        pc.put("x.txt", "mine", Duration::ZERO);
        pc.put("y", "a file", Duration::ZERO);
        let opts = PlanOptions {
            overrides: [(id(ID), first), (id(OTHER), second)].into(),
            ..Default::default()
        };
        let plan = pc.plan_with(&opts);
        let written = plan.totals.actions.written().files;
        let folder = Rename(pc.at("y (restored)"));
        assert_eq!(actions(&plan)[1], folder);
        assert_eq!(written, 2, "{second:?}: one file and one folder");
    }
}

#[test]
fn a_second_file_is_kept_once() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{DOCUMENTS}\Game");
    pc.save(ID, "a.txt", "first");
    pc.save(ID, "A.txt", "second");
    pc.save(OTHER, "a.txt", "second");
    let mut plan = pc.plan(S::Skip);
    let second = Rename(pc.at("A (restored).txt"));
    assert_eq!(actions(&plan), [Create, second]);
    plan.findings.remove(0);
    assert_eq!(actions(&plan), [SkipIdentical]);
    // Without a hash nobody knows whether they are the same.
    for entry in [1, 2] {
        pc.manifest["entries"][entry]["blake3"] = Value::Null;
    }
    assert_eq!(pc.plan(S::Skip).totals.actions.rename.files, 2);
}

/// Findings in the other order too.
fn in_both_orders(mut pc: Pc, check: impl Fn(&Pc)) {
    check(&pc);
    pc.manifest["findings"].as_array_mut().unwrap().reverse();
    check(&pc);
    pc.manifest["entries"].as_array_mut().unwrap().reverse();
    check(&pc);
}

/// The file on the disk has the content, but the plan replaces it.
#[test]
fn a_copy_that_is_replaced_is_not_enough() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{DOCUMENTS}\Game");
    pc.save(ID, "x.txt", "keep");
    pc.save(OTHER, "x (restored).txt", "other");
    pc.put("x.txt", "mine", Duration::ZERO);
    pc.put("x (restored).txt", "keep", Duration::ZERO);
    let opts = PlanOptions {
        overrides: [(id(ID), S::Rename), (id(OTHER), S::Overwrite)].into(),
        ..Default::default()
    };
    in_both_orders(pc, |pc| {
        let plan = pc.plan_with(&opts);
        let of = |finding| {
            let mut found = plan.findings.iter().filter(|f| f.id == id(finding));
            found.next().unwrap().entries[0].result.clone().unwrap()
        };
        assert_eq!(of(ID).action, Rename(pc.at("x (restored 2).txt")));
        assert_eq!(of(OTHER).action, FileAction::Overwrite);
    });
}

/// One entry is already there, another one for the same place would replace it.
#[test]
fn an_identical_file_is_not_lost() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{DOCUMENTS}\Game");
    pc.save(ID, "x.txt", "keep");
    pc.save(OTHER, "x.txt", "other");
    pc.put("x.txt", "keep", Duration::days(1));
    in_both_orders(pc, |pc| {
        let plan = pc.plan(S::Overwrite);
        let all = plan.totals.actions;
        // Both contents are in the folder afterwards.
        assert_eq!(all.rename.files, 1);
        assert_eq!(all.identical.files + all.overwrite.files, 1);
    });
}
