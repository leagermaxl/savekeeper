//! Files covered by several findings (SPEC-10 §4.3 «Дедуп») when the walks of
//! the findings differ: nothing is left to a finding that does not write it.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::sync::Arc;

use globset::{Glob, GlobSet};

use super::test_fs::{Outcome, TestExcludes, World};
use super::*;
use crate::{EntryKind, FindingStatus};

fn globs(patterns: &[&str]) -> GlobSet {
    let mut set = GlobSet::builder();
    for pattern in patterns {
        set.add(Glob::new(pattern).unwrap());
    }
    set.build().unwrap()
}

/// The only finding that saved `source`.
fn owner(out: &Outcome, source: &str) -> FindingId {
    let owners: Vec<_> = out
        .entries
        .iter()
        .filter(|e| e.source.as_str() == source)
        .map(|e| e.finding_id.clone())
        .collect();
    assert_eq!(owners.len(), 1, "{source}: {:?}", out.sources());
    owners[0].clone()
}

/// `bin` is a conditional name exclusion: inside an excluded path it is still
/// an explicit root (SPEC-03 §4.5).
#[test]
fn nested_bin_in_an_excluded_path_is_saved() {
    let mut world = World::new();
    world.write(r"{PROGRAMFILES}\Game\a.cfg", b"x");
    world.write(r"{PROGRAMFILES}\Game\bin\player.sav", b"x");
    world.excludes = Arc::new(TestExcludes {
        paths: vec![world.path("{PROGRAMFILES}")],
        ..TestExcludes::default()
    });
    let game = world.set(r"{PROGRAMFILES}\Game", &[], &[]);
    let bin = world.set(r"{PROGRAMFILES}\Game\bin", &[], &[]);
    let out = world.run(&[game.clone(), bin.clone()]);
    out.result.as_ref().unwrap();
    assert_eq!(owner(&out, r"{PROGRAMFILES}\Game\a.cfg"), game.id);
    assert_eq!(owner(&out, r"{PROGRAMFILES}\Game\bin\player.sav"), bin.id);
    for finding in [&game, &bin] {
        assert_eq!(
            out.state.findings[&finding.id].status(),
            FindingStatus::Complete
        );
    }
}

/// The outer finding is an explicit root, the nested one is not: what only
/// the filter of the nested one excludes stays with the outer one.
#[test]
fn files_excluded_for_the_rival_stay_with_the_finding() {
    let mut world = World::new();
    for file in ["top", r"sub\kept", r"sub\cache\f", r"all\f"] {
        world.write(&format!(r"{{APPDATA}}\Game\{file}"), b"x");
    }
    world.excludes = Arc::new(TestExcludes {
        user_paths: globs(&["**/Game", "**/Game/sub/cache", "**/Game/all/*"]),
        ..TestExcludes::default()
    });
    let game = world.set(r"{APPDATA}\Game", &[], &[]);
    let sub = world.set(r"{APPDATA}\Game\sub", &[], &[]);
    let all = world.set(r"{APPDATA}\Game\all", &[], &[]);
    let out = world.run(&[game.clone(), sub.clone(), all.clone()]);
    out.result.as_ref().unwrap();
    assert_eq!(owner(&out, r"{APPDATA}\Game\top"), game.id);
    assert_eq!(owner(&out, r"{APPDATA}\Game\sub\kept"), sub.id);
    assert_eq!(owner(&out, r"{APPDATA}\Game\sub\cache\f"), game.id);
    assert_eq!(owner(&out, r"{APPDATA}\Game\all\f"), game.id);
}

/// A finding with `include` never writes empty folders.
#[test]
fn empty_folder_under_a_rival_with_include_is_saved() {
    let world = World::new();
    world.write(r"{APPDATA}\App\sub\f", b"x");
    fs::create_dir(world.path(r"{APPDATA}\App\sub").join("void")).unwrap();
    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let sub = world.set(r"{APPDATA}\App\sub", &["**"], &[]);
    let out = world.run(&[app.clone(), sub.clone()]);
    out.result.as_ref().unwrap();
    assert_eq!(owner(&out, r"{APPDATA}\App\sub\f"), sub.id);
    assert_eq!(owner(&out, r"{APPDATA}\App\sub\void"), app.id);
    assert!(out.entries.iter().any(|e| e.kind == EntryKind::Dir));
}
