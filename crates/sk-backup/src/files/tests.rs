//! File phase tests (SPEC-10 T-10-07, §5, §6) on real files in a temp folder.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::sync::Arc;

use sk_core::events::{BackupPhase, Event};
use sk_core::model::{Category, Finding};

use super::test_fs::{ranked, HookSink, TestExcludes, World};
use super::*;
use crate::sink::{DirSink, SinkError, ZipSink};
use crate::{EntryFlag, EntryKind, FindingStatus};

fn status(state: &FilesState, finding: &Finding) -> FindingStatus {
    state.findings[&finding.id].status()
}

#[test]
fn writes_files_with_entries_totals_and_progress() {
    let world = World::new();
    let save = world.write(r"{APPDATA}\Game\SL2\ER0000.sl2", b"save");
    world.write(r"{APPDATA}\Game\aux~1.txt", b"");
    let config = world.write(r"{HOME}\.gitconfig", b"[user]");
    let game = world.set(r"{APPDATA}\Game", &[], &[]);
    let git = world.file(r"{HOME}\.gitconfig");

    let mut out = world.run(&[game.clone(), git.clone()]);
    out.result.unwrap();
    let entry = &out.entries[0];
    assert_eq!(entry.kind, EntryKind::File);
    assert_eq!(entry.source.as_str(), r"{APPDATA}\Game\SL2\ER0000.sl2");
    let archive_path = format!("files/{}/SL2/ER0000.sl2", game.id.as_str());
    assert_eq!(entry.archive_path, archive_path);
    assert_eq!(entry.size, 4);
    assert_eq!(
        entry.blake3.as_deref(),
        Some(blake3::hash(b"save").to_hex().as_str())
    );
    assert_eq!(
        entry.mtime,
        Some(fs::metadata(&save).unwrap().modified().unwrap().into())
    );
    assert!(entry.flags.is_empty());
    assert_eq!(fs::read(world.out().join(archive_path)).unwrap(), b"save");
    assert_eq!(
        out.entries[2].archive_path,
        format!("files/{}/.gitconfig", git.id.as_str())
    );
    // The sources are intact.
    assert_eq!(fs::read(save).unwrap(), b"save");
    assert_eq!(fs::read(config).unwrap(), b"[user]");

    assert_eq!(status(&out.state, &game), FindingStatus::Complete);
    assert_eq!(out.state.findings[&game.id].stats().file_count, 2);
    let totals = out.state.totals();
    assert_eq!((totals.files, totals.bytes), (3, 10));
    assert_eq!((totals.locked, totals.errors), (0, 0));

    let mut last = None;
    while let Ok(event) = out.events.try_recv() {
        last = Some(event);
    }
    assert_eq!(
        last,
        Some(Event::BackupProgress {
            bytes_done: 10,
            bytes_total: 10,
            files_done: 3,
            files_total: 3,
            current: Some(r"{HOME}\.gitconfig".to_owned()),
        })
    );
}

#[test]
fn only_selected_findings_most_important_first() {
    let world = World::new();
    let make = |name: &str, category, score| {
        world.write(&format!(r"{{APPDATA}}\{name}\f"), b"x");
        ranked(
            world.set(&format!(r"{{APPDATA}}\{name}"), &[], &[]),
            category,
            score,
        )
    };
    let findings = [
        make("cache", Category::Cache, 1.0),
        make("config", Category::AppConfig, 0.9),
        make("save-low", Category::GameSave, 0.2),
        make("save-high", Category::GameSave, 0.8),
        make("keys", Category::Credentials, 0.1),
        make("unselected", Category::Credentials, 1.0),
    ];
    let selection: BTreeSet<_> = findings[..5].iter().map(|f| f.id.clone()).collect();
    let mut sink = DirSink::create(&world.out()).unwrap();
    let out = world.run_selected(&mut sink, &findings, &selection);
    out.result.as_ref().unwrap();
    assert_eq!(
        out.sources(),
        [
            r"{APPDATA}\keys\f",
            r"{APPDATA}\save-high\f",
            r"{APPDATA}\save-low\f",
            r"{APPDATA}\config\f",
            r"{APPDATA}\cache\f",
        ]
    );
}

#[test]
fn include_exclude_and_global_exclusions() {
    let world = World::new();
    for file in [
        "a.sav",
        "a.log",
        "sub/b.SAV",
        "skip/c.sav",
        "node_modules/d.sav",
    ] {
        world.write(&format!(r"{{APPDATA}}\Game\{file}"), b"x");
    }
    fs::create_dir(world.path(r"{APPDATA}\Game\void")).unwrap();
    let game = world.set(r"{APPDATA}\Game", &["**/*.sav"], &["skip/**"]);
    let out = world.run(&[game]);
    out.result.as_ref().unwrap();
    assert_eq!(
        out.sources(),
        [r"{APPDATA}\Game\a.sav", r"{APPDATA}\Game\sub\b.SAV"]
    );
}

/// SPEC-03 §4.5 `explicit_root`: saves in Program Files are not lost, neither
/// to the path exclusion nor to a user path glob, which Measure ignores there.
#[test]
fn root_inside_an_excluded_path_keeps_only_name_exclusions() {
    let mut world = World::new();
    for root in [r"{PROGRAMFILES}\Steam\userdata", r"{APPDATA}\Game"] {
        for file in ["save", r"backup\old", r"node_modules\m"] {
            world.write(&format!(r"{root}\{file}"), b"x");
        }
    }
    world.excludes = Arc::new(TestExcludes {
        paths: vec![world.path("{PROGRAMFILES}")],
        user_paths: globset::GlobSet::builder()
            .add(globset::Glob::new("**/backup/**").unwrap())
            .build()
            .unwrap(),
    });
    let out = world.run(&[
        world.set(r"{PROGRAMFILES}\Steam\userdata", &[], &[]),
        world.set(r"{APPDATA}\Game", &[], &[]),
    ]);
    out.result.as_ref().unwrap();
    assert_eq!(
        out.sources(),
        [
            r"{PROGRAMFILES}\Steam\userdata\backup\old",
            r"{PROGRAMFILES}\Steam\userdata\save",
            // Elsewhere the whole set applies.
            r"{APPDATA}\Game\save",
        ]
    );
}

#[test]
fn nested_findings_write_each_file_once_into_the_most_specific() {
    let world = World::new();
    for file in ["top", "sub/x.cfg", "sub/y.dat", "tree/z", "one.ini"] {
        world.write(&format!(r"{{APPDATA}}\App\{file}"), b"1");
    }
    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let cfg = world.set(r"{APPDATA}\App\sub", &["*.cfg"], &[]);
    let tree = world.set(r"{APPDATA}\App\tree", &[], &[]);
    let ini = world.file(r"{APPDATA}\App\one.ini");
    let out = world.run(&[app.clone(), cfg.clone(), tree.clone(), ini.clone()]);
    out.result.as_ref().unwrap();

    let owner = |source: &str| {
        let owners: Vec<_> = out
            .entries
            .iter()
            .filter(|e| e.source.as_str() == source)
            .map(|e| e.finding_id.clone())
            .collect();
        assert_eq!(owners.len(), 1, "{source}");
        owners[0].clone()
    };
    assert_eq!(out.entries.len(), 5);
    assert_eq!(owner(r"{APPDATA}\App\top"), app.id);
    assert_eq!(owner(r"{APPDATA}\App\sub\x.cfg"), cfg.id);
    assert_eq!(owner(r"{APPDATA}\App\sub\y.dat"), app.id);
    assert_eq!(owner(r"{APPDATA}\App\tree\z"), tree.id);
    assert_eq!(owner(r"{APPDATA}\App\one.ini"), ini.id);
}

#[test]
fn same_root_prefers_include_and_a_covered_finding_is_complete() {
    let world = World::new();
    world.write(r"{APPDATA}\App\x.cfg", b"1");
    let all = world.set(r"{APPDATA}\App", &[], &[]);
    let cfg = world.set(r"{APPDATA}\App", &["*.cfg"], &[]);
    let out = world.run(&[all.clone(), cfg.clone()]);
    out.result.as_ref().unwrap();
    assert_eq!(out.entries.len(), 1);
    assert_eq!(out.entries[0].finding_id, cfg.id);
    // Nothing of its own, but nothing is missing either.
    assert_eq!(status(&out.state, &all), FindingStatus::Complete);
    assert_eq!(out.state.findings[&all.id].files, 0);
}

#[test]
fn empty_folders_are_entries() {
    let world = World::new();
    world.write(r"{APPDATA}\App\file", b"1");
    fs::create_dir_all(world.path(r"{APPDATA}\App\a\empty")).unwrap();
    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let out = world.run(std::slice::from_ref(&app));
    out.result.as_ref().unwrap();
    let dir = &out.entries[0];
    assert_eq!(dir.kind, EntryKind::Dir);
    assert_eq!(dir.source.as_str(), r"{APPDATA}\App\a\empty");
    assert_eq!((dir.size, dir.blake3.as_deref()), (0, None));
    assert!(world.out().join(&dir.archive_path).is_dir());
    assert_eq!(out.entries.len(), 2);
    assert_eq!(out.state.totals().files, 1);
}

#[test]
fn findings_without_files_are_skipped() {
    let world = World::new();
    fs::create_dir_all(world.path(r"{APPDATA}\Empty")).unwrap();
    let findings = [
        world.set(r"{APPDATA}\Empty", &[], &[]),
        world.set(r"{APPDATA}\Missing", &[], &[]),
        world.file(r"{APPDATA}\missing.ini"),
    ];
    let out = world.run(&findings);
    out.result.unwrap();
    for finding in &findings {
        assert_eq!(status(&out.state, finding), FindingStatus::Skipped);
    }
    let errors: Vec<_> = out
        .state
        .errors
        .iter()
        .map(|e| (e.code, e.source.as_ref().unwrap().as_str()))
        .collect();
    assert_eq!(
        errors,
        [
            (ErrorCode::NotFound, r"{APPDATA}\Empty"),
            (ErrorCode::NotFound, r"{APPDATA}\Missing"),
            (ErrorCode::NotFound, r"{APPDATA}\missing.ini"),
        ]
    );
}

#[test]
fn invalid_glob_fails_the_finding_only() {
    let world = World::new();
    world.write(r"{APPDATA}\App\file", b"1");
    let bad = world.set(r"{APPDATA}\App", &["[z-a]"], &[]);
    let good = world.set(r"{APPDATA}\App", &[], &[]);
    let out = world.run(&[bad.clone(), good.clone()]);
    out.result.unwrap();
    assert_eq!(status(&out.state, &bad), FindingStatus::Failed);
    assert_eq!(status(&out.state, &good), FindingStatus::Complete);
}

/// FR-10-15.
#[test]
fn cloud_only_files_are_skipped_with_their_size() {
    let mut world = World::new();
    world.write(r"{DOCUMENTS}\local.txt", b"1");
    let cloud = world.write(r"{DOCUMENTS}\photo.jpg", b"12345");
    world.fs.cloud_only.push(cloud);
    let docs = world.set(r"{DOCUMENTS}", &[], &[]);

    let out = world.run(std::slice::from_ref(&docs));
    out.result.as_ref().unwrap();
    assert_eq!(out.sources(), [r"{DOCUMENTS}\local.txt"]);
    assert_eq!(status(&out.state, &docs), FindingStatus::Partial);
    let error = &out.state.errors[0];
    assert_eq!(error.code, ErrorCode::CloudOnly);
    assert_eq!(
        error.source.as_ref().unwrap().as_str(),
        r"{DOCUMENTS}\photo.jpg"
    );
    let outcome = &out.state.findings[&docs.id];
    assert_eq!((outcome.cloud_only_files, outcome.cloud_only_bytes), (1, 5));
}

#[test]
fn cloud_only_single_file_is_partial() {
    let mut world = World::new();
    let cloud = world.write(r"{DOCUMENTS}\photo.jpg", b"12345");
    world.fs.cloud_only.push(cloud);
    let photo = world.file(r"{DOCUMENTS}\photo.jpg");
    let out = world.run(std::slice::from_ref(&photo));
    out.result.unwrap();
    assert!(out.entries.is_empty());
    assert_eq!(status(&out.state, &photo), FindingStatus::Partial);
}

#[test]
fn cancel_stops_between_files_and_keeps_what_is_written() {
    let world = World::new();
    for i in 0..5 {
        world.write(&format!(r"{{APPDATA}}\App\{i}"), b"x");
    }
    world.write(r"{APPDATA}\Later\f", b"x");
    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let later = world.set(r"{APPDATA}\Later", &[], &[]);
    let cancel = world.cancel.clone();
    let mut sink = HookSink(move |path| {
        if path.ends_with("/1") {
            cancel.cancel();
        }
        Ok(())
    });
    let out = world.run_into(&mut sink, &[app.clone(), later.clone()]);
    assert!(matches!(out.result, Err(FilesError::Cancelled)));
    // The entries of the finished files are on disk.
    assert_eq!(out.entries.len(), 2);
    assert_eq!(status(&out.state, &app), FindingStatus::Partial);
    assert!(!out.state.findings.contains_key(&later.id));
}

#[test]
fn write_error_stops_the_phase_a_rejected_name_does_not() {
    let world = World::new();
    for name in ["a", "b", "c"] {
        world.write(&format!(r"{{APPDATA}}\App\{name}"), b"x");
    }
    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let mut sink = HookSink(|path| {
        if path.ends_with("/a") {
            Err(SinkError::Duplicate(path.to_owned()))
        } else if path.ends_with("/c") {
            Err(SinkError::Target(io::Error::from(
                io::ErrorKind::StorageFull,
            )))
        } else {
            Ok(())
        }
    });
    let out = world.run_into(&mut sink, std::slice::from_ref(&app));
    assert!(
        matches!(&out.result, Err(FilesError::Target(e)) if e.kind() == io::ErrorKind::StorageFull)
    );
    assert_eq!(out.sources(), [r"{APPDATA}\App\b"]);
    assert_eq!(out.state.errors.len(), 1);
    assert_eq!(out.state.errors[0].code, ErrorCode::NameInvalid);
}

#[test]
fn file_deleted_after_listing_is_not_found() {
    let world = World::new();
    world.write(r"{APPDATA}\App\a", b"x");
    let gone = world.write(r"{APPDATA}\App\b", b"x");
    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let mut sink = HookSink(move |path| {
        if path.ends_with("/a") {
            fs::remove_file(&gone).unwrap();
        }
        Ok(())
    });
    let out = world.run_into(&mut sink, std::slice::from_ref(&app));
    out.result.unwrap();
    assert_eq!(out.state.errors[0].code, ErrorCode::NotFound);
    assert_eq!(status(&out.state, &app), FindingStatus::Partial);
}

#[test]
fn file_changed_while_read_is_flagged() {
    let world = World::new();
    let path = world.write(r"{APPDATA}\App\save", b"old");
    let app = world.set(r"{APPDATA}\App", &[], &[]);
    let mut sink = HookSink(move |_| {
        fs::write(&path, b"longer").unwrap();
        Ok(())
    });
    let out = world.run_into(&mut sink, &[app]);
    out.result.unwrap();
    assert_eq!(out.entries[0].flags, [EntryFlag::ChangedDuringRead]);
    assert_eq!(out.entries[0].size, 6);
}

#[test]
fn zip_has_every_entry_of_the_log() {
    let world = World::new();
    for file in ["a.txt", "sub/b.png", "sub/Документ.docx"] {
        world.write(&format!(r"{{DOCUMENTS}}\{file}"), file.as_bytes());
    }
    let zip_path = world.dir.path().join("out.zip");
    let mut sink = ZipSink::create(&zip_path, 6).unwrap();
    let out = world.run_into(&mut sink, &[world.set(r"{DOCUMENTS}", &[], &[])]);
    out.result.unwrap();
    Box::new(sink).finish().unwrap();

    let mut zip = zip::ZipArchive::new(File::open(zip_path).unwrap()).unwrap();
    assert_eq!(zip.len(), 3);
    for entry in &out.entries {
        let mut content = Vec::new();
        zip.by_name(&entry.archive_path)
            .unwrap()
            .read_to_end(&mut content)
            .unwrap();
        assert_eq!(
            entry.blake3.as_deref(),
            Some(blake3::hash(&content).to_hex().as_str())
        );
    }
}

#[test]
fn large_file_reports_progress_while_it_is_read() {
    let world = World::new();
    world.write(r"{APPDATA}\App\big", &vec![7u8; 20 << 20]);
    let mut out = world.run(&[world.set(r"{APPDATA}\App", &[], &[])]);
    out.result.unwrap();
    let mut done = Vec::new();
    let phase = BackupPhase::Files;
    assert_eq!(
        out.events.try_recv().unwrap(),
        Event::BackupPhaseStarted { phase }
    );
    while let Ok(Event::BackupProgress { bytes_done, .. }) = out.events.try_recv() {
        done.push(bytes_done >> 20);
    }
    assert_eq!(done, [8, 16, 20]);
}

/// A root given as a literal path and a name that reads like an unknown token.
#[test]
fn sources_are_templates() {
    let world = World::new();
    world.write(r"{APPDATA}\App\file", b"x");
    fs::write(world.path(r"{APPDATA}\App").join("{FOO}"), b"x").unwrap();
    let mut finding = world.set(r"{APPDATA}\App", &[], &[]);
    // A literal root is not copied into the manifest.
    if let Target::FileSet { root, resolved, .. } = &mut finding.target {
        *root = PathTemplate::parse(&resolved.to_string_lossy()).unwrap();
    }
    let id = world.path(r"{APPDATA}").join("{BAR}.ini");
    fs::write(&id, b"x").unwrap();
    let mut single = world.file(r"{APPDATA}\x");
    if let Target::File { path, resolved } = &mut single.target {
        *path = PathTemplate::from_path(&id, &world.env);
        *resolved = id;
    }
    let out = world.run(&[finding, single]);
    out.result.as_ref().unwrap();
    assert!(out.entries[1].archive_path.ends_with("/{FOO}"));
    assert_eq!(
        out.sources(),
        [
            r"{APPDATA}\App\file",
            r"{APPDATA}\App\%7BFOO%7D",
            r"{APPDATA}\%7BBAR%7D.ini",
        ]
    );
}

#[cfg(unix)]
#[test]
fn links_are_recorded_and_not_followed() {
    let world = World::new();
    let target = world.write(r"{DOCUMENTS}\real\f", b"x");
    world.write(r"{APPDATA}\App\file", b"x");
    let link = world.path(r"{APPDATA}\App\link");
    std::os::unix::fs::symlink(target.parent().unwrap(), link).unwrap();
    let out = world.run(&[world.set(r"{APPDATA}\App", &[], &[])]);
    out.result.unwrap();
    assert_eq!(out.entries.len(), 2);
    assert_eq!(out.entries[1].kind, EntryKind::Symlink);
    assert_eq!(
        out.entries[1].link_target.as_deref(),
        Some(r"{DOCUMENTS}\real")
    );
}
