//! `ScanPipeline::insert_user_finding`: no file of the added folder is left
//! without a finding that saves it (SPEC-01 §4.4, SPEC-11 §4.13).

use std::collections::BTreeSet;

use sk_core::fs::ReparseKind;
use sk_core::model::ScanReport;
use sk_engine::UserFindingOutcome;

use super::insert::*;
use super::*;

/// The same row: a folder the walk of the selected finding does not reach.
#[test]
fn a_folder_the_backup_does_not_reach_is_added() {
    let outer = finding("outer", file_set("App", &[], &[]), Category::AppData);
    let id = outer.id.clone();
    let new = user("App/Link/Sub", Category::AppData);
    let sub = at("App/Link/Sub");
    let normal = || {
        let mut fs = MemFs::new();
        fs.add_dir(sub.to_str().unwrap());
        fs
    };
    let mut junction = normal();
    junction.add_reparse(at("App/Link").to_str().unwrap(), ReparseKind::Junction);
    let mut symlink = normal();
    symlink.add_reparse(at("App/Link").to_str().unwrap(), ReparseKind::Symlink);
    let mut cloud = normal();
    cloud.add_reparse(
        at("App/Link").to_str().unwrap(),
        ReparseKind::CloudPlaceholder,
    );
    // The backup does not follow a link even as the root of a finding.
    let mut root_junction = normal();
    root_junction.add_reparse(at("App").to_str().unwrap(), ReparseKind::Junction);
    let mut root_cloud = normal();
    root_cloud.add_reparse(at("App").to_str().unwrap(), ReparseKind::CloudPlaceholder);

    for (name, fs, exclude, included) in [
        ("folder", normal(), &[][..], true),
        ("cloud folder", cloud, &[], true),
        ("other glob", normal(), &["*.iso"], true),
        // The scan falls back to the built-in exclusions as well.
        ("broken glob", normal(), &["[", "Sub"], true),
        ("junction", junction, &[], false),
        ("symlink", symlink, &[], false),
        ("junction as the root", root_junction, &[], false),
        ("cloud folder as the root", root_cloud, &[], true),
        ("missing", MemFs::new(), &[], false),
        ("glob", normal(), &["sub"], false),
        ("glob above", normal(), &["**/App/Link"], false),
    ] {
        let (mut report, _) = report(vec![outer.clone()]);
        let mut selection = BTreeSet::from([id.clone()]);
        let outcome = insert_on((fs, exclude), &mut report, &mut selection, new.clone());
        let expected = if included {
            UserFindingOutcome::AlreadyIncluded { parent: id.clone() }
        } else {
            added(&new, 0)
        };
        assert_eq!(outcome, expected, "{name}");
        if !included {
            // The folder is saved by its own finding, with all its files.
            assert!(selection.contains(&new.id), "{name}");
            let user = by(&report, "user");
            assert!(user.default_selected, "{name}");
            assert_eq!(globs(user), (&[][..], &[][..]), "{name}");
        }
    }
}

/// `explicit_root` as in the backup (SPEC-03 §4.5): a root in an excluded
/// path is walked, unless its own name is excluded too.
#[test]
fn a_selected_root_in_an_excluded_path_includes_its_folders() {
    for (root, included) in [
        ("Program Files/X", true),
        ("Program Files/X/node_modules", false),
    ] {
        let outer = finding("outer", file_set(root, &[], &[]), Category::AppData);
        let id = outer.id.clone();
        let (mut report, _) = report(vec![outer]);
        let mut selection = BTreeSet::from([id.clone()]);
        let new = user(&format!("{root}/Data"), Category::AppData);
        let outcome = insert(&mut report, &mut selection, new.clone());
        let expected = if included {
            UserFindingOutcome::AlreadyIncluded { parent: id }
        } else {
            added(&new, 0)
        };
        assert_eq!(outcome, expected, "{root}");
    }
}

/// An important finding that skips a part of its folder is not cut out of an
/// unimportant folder of the user, nor of an outer one: nobody would save
/// that part.
#[test]
fn a_partial_finding_inside_stays_in_the_folder() {
    for (include, exclude) in [(&["*.json"][..], &[][..]), (&[], &["build/**"])] {
        for outer_category in [Category::Unknown, Category::AppData] {
            let outer = finding("outer", file_set("Out", &[], &[]), outer_category);
            let part = finding(
                "part",
                file_set("Out/Stuff/App", include, exclude),
                Category::AppConfig,
            );
            let whole = finding(
                "whole",
                file_set("Out/Stuff/Saves", &[], &[]),
                Category::GameSave,
            );
            let (mut report, mut selection) = report(vec![outer, part, whole]);
            let outer_before = globs(by(&report, "outer")).1.to_vec();

            let new = user("Out/Stuff", Category::Unknown);
            assert_eq!(
                insert(&mut report, &mut selection, new.clone()),
                added(&new, 2)
            );
            let check = |report: &ScanReport| {
                assert_eq!(globs(by(report, "user")).1, ["Saves/**"]);
                assert!(is_nested(by(report, "part")));
                assert!(!is_nested(by(report, "whole")));
                assert!(by(report, "whole").default_selected);
                // It loses only what `whole` saves.
                let mut expected = outer_before.clone();
                expected.push("Stuff/Saves/**".to_owned());
                expected.sort();
                expected.dedup();
                assert_eq!(globs(by(report, "outer")).1, expected);
                assert_consistent(report);
            };
            check(&report);
            // Still so after the next folders, elsewhere and around.
            insert(&mut report, &mut selection, user2("Other"));
            check(&report);
        }
    }
}

/// A folder of the user around another one keeps the partial findings too.
#[test]
fn a_second_folder_around_the_first_loses_nothing() {
    let part = finding(
        "part",
        file_set("A/B/App", &["*.json"], &[]),
        Category::AppConfig,
    );
    let (mut report, mut selection) = report(vec![part]);
    insert(&mut report, &mut selection, user("A/B", Category::Unknown));
    let outer = user2("A");
    insert(&mut report, &mut selection, outer);
    for title in ["user", "user2"] {
        assert!(globs(by(&report, title)).1.is_empty(), "{title}");
    }
    assert!(is_nested(by(&report, "part")));
    assert!(is_nested(by(&report, "user")));
    assert_consistent(&report);
}

/// An alternative is not selected, so the folder must keep its files.
#[test]
fn an_alternative_inside_is_not_cut_out() {
    let mut other = finding(
        "other",
        file_set("Stuff/Other", &[], &[]),
        Category::AppConfig,
    );
    other.tags = vec!["alternative".to_owned()];
    let (mut report, mut selection) = report(vec![other]);
    let new = user("Stuff", Category::Unknown);
    assert_eq!(
        insert(&mut report, &mut selection, new.clone()),
        added(&new, 0)
    );
    assert!(globs(by(&report, "user")).1.is_empty());
    assert_eq!(selection, BTreeSet::from([new.id]));
    assert!(!is_nested(by(&report, "other")));
}

/// The user's finding replaces a nested one and is nested no more: it is
/// selected by default whatever its size.
#[test]
fn a_replacement_of_a_nested_finding_stays_selected_by_default() {
    let outer = finding("outer", file_set("P", &[], &[]), Category::Unknown);
    let old = finding("old", file_set("P/Stuff", &[], &[]), Category::Unknown);
    let save = finding(
        "save",
        file_set("P/Stuff/Saves", &[], &[]),
        Category::GameSave,
    );
    let (mut report, mut selection) = report(vec![outer, old, save]);
    assert!(is_nested(by(&report, "old")));
    let mut new = user("P/Stuff", Category::AppData);
    new.stats = Some(stats(1 << 40));
    insert(&mut report, &mut selection, new);
    let user = by(&report, "user");
    assert!(!is_nested(user) && user.default_selected);
    assert!(user.tags.is_empty(), "{:?}", user.tags);
    assert_eq!(report.totals.all.selected_count, 1);
}
