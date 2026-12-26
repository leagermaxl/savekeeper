//! Backups that are cancelled or cannot be written, at every stage (FR-10-08, §5).

#![allow(clippy::unwrap_used)]

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sk_system::ExportError;
use sk_testkit::in_time;

use super::owned::Kind;
use super::test_util::*;
use super::*;
use crate::{BackupStatus, ErrorCode, FindingStatus};

/// Files of the container before which a backup is stopped: one of every phase.
const STAGES: [&str; 6] = [
    "system/",
    "registry/",
    "files/",
    "report.html",
    "README.txt",
    "manifest.json",
];

/// Those after which all files are written.
const COMPLETING: [&str; 3] = ["report.html", "README.txt", "manifest.json"];

/// Stops with `stop` before the first file that starts with `stage`; only once, so that
/// the `.partial` can be completed.
fn stop_at(
    world: &mut World,
    stage: &'static str,
    stop: impl Fn() -> SinkError + Send + Sync + 'static,
) {
    let stopped = AtomicBool::new(false);
    world.on_file(move |path| {
        if path.starts_with(stage) && !stopped.swap(true, Ordering::SeqCst) {
            return Err(stop());
        }
        Ok(())
    });
}

/// Checks what a stopped backup left.
fn assert_stopped(world: &World, partial: Option<&Path>, code: ErrorCode) {
    let keep = world.options.keep_partial_on_cancel;
    assert_eq!(partial.is_some(), keep);
    assert!(!world.secret_left(partial), "a key is left");
    let Some(partial) = partial else {
        assert!(world.in_target().is_empty(), "{:?}", world.in_target());
        return;
    };
    assert_eq!(world.in_target().len(), 1, "{:?}", world.in_target());
    assert!(partial.to_string_lossy().ends_with(".partial"));
    let manifest = assert_consistent(partial);
    assert_eq!(manifest.status, BackupStatus::Incomplete);
    let last = manifest.errors.last().unwrap();
    assert_eq!((last.code, &last.finding_id), (code, &None));
}

#[tokio::test]
async fn cancel_at_every_stage() {
    for format in FORMATS {
        for keep in [false, true] {
            for stage in STAGES {
                in_time(Duration::from_secs(5), async || {
                    let mut world = World::new(format).keep_partial(keep);
                    let cancel = world.ctx.cancel.clone();
                    stop_at(&mut world, stage, move || {
                        cancel.cancel();
                        SinkError::Cancelled
                    });
                    let started = Instant::now();
                    let error = world.run().await.unwrap_err();
                    let elapsed = started.elapsed();
                    assert!(error.is_cancelled());
                    let BackupError::Cancelled { partial } = error else {
                        panic!("{error:?}");
                    };
                    assert_stopped(&world, partial.as_deref(), ErrorCode::Cancelled);
                    assert!(world.logged().is_empty());
                    elapsed
                })
                .await;
            }
        }
    }
}

#[tokio::test]
async fn cancel_while_an_export_runs() {
    for keep in [false, true] {
        let mut world = World::new(BackupFormat::Zip).keep_partial(keep);
        let cancel = world.ctx.cancel.clone();
        world.after_export(move |_| {
            cancel.cancel();
            Err(ExportError::Cancelled)
        });
        let BackupError::Cancelled { partial } = world.run().await.unwrap_err() else {
            panic!();
        };
        assert_stopped(&world, partial.as_deref(), ErrorCode::Cancelled);
        if let Some(partial) = partial {
            // Findings the backup did not reach are not saved.
            let manifest = manifest(&partial);
            assert_eq!(manifest.findings.len(), 5);
            assert!(manifest
                .findings
                .iter()
                .all(|f| f.status == FindingStatus::Failed));
        }
    }
}

#[tokio::test]
async fn cancel_before_finalize() {
    for format in FORMATS {
        for keep in [false, true] {
            let world = World::new(format).keep_partial(keep);
            let session = world.begin().await.unwrap();
            world.ctx.cancel.cancel();
            let BackupError::Cancelled { partial } =
                finalize(session, &world.ctx).await.unwrap_err()
            else {
                panic!();
            };
            assert_stopped(&world, partial.as_deref(), ErrorCode::Cancelled);
        }
    }
}

#[tokio::test]
async fn full_disk_and_lost_target_at_every_stage() {
    for format in FORMATS {
        for keep in [false, true] {
            for stage in STAGES {
                for kind in [ErrorKind::StorageFull, ErrorKind::NotConnected] {
                    let mut world = World::new(format).keep_partial(keep);
                    stop_at(&mut world, stage, move || SinkError::Target(kind.into()));
                    let partial = match world.run().await.unwrap_err() {
                        BackupError::DiskFull {
                            required_bytes,
                            partial,
                            source,
                        } => {
                            assert_eq!(source.kind(), kind);
                            assert!(kind == ErrorKind::StorageFull && required_bytes > 50 << 20);
                            partial
                        }
                        BackupError::TargetLost { partial, source } => {
                            assert_eq!(source.kind(), kind);
                            assert_eq!(kind, ErrorKind::NotConnected);
                            partial
                        }
                        other => panic!("{other:?}"),
                    };
                    if COMPLETING.contains(&stage) {
                        assert_kept(&world, &partial.unwrap(), ErrorCode::Io);
                    } else {
                        assert_stopped(&world, partial.as_deref(), ErrorCode::Io);
                    }
                }
            }
        }
    }
}

/// Checks that a container with all files is kept with its journal.
fn assert_kept(world: &World, partial: &Path, code: ErrorCode) {
    let manifest = assert_consistent(partial);
    assert_eq!(manifest.status, BackupStatus::Incomplete);
    assert!(!manifest.verification.performed);
    assert_eq!(manifest.errors.last().unwrap().code, code);
    let journal = match world.options.format {
        BackupFormat::Zip => world.target().join("backup.zip.partial.entries.jsonl"),
        BackupFormat::Dir => partial.join("entries.jsonl"),
    };
    assert!(journal.exists());
    let names = world.in_target();
    assert!(names.iter().all(|n| n.contains(".partial")), "{names:?}");
}

/// All files are written, but the container cannot be completed: neither before the
/// verification nor without one, and the target takes nothing more.
#[tokio::test]
async fn failed_seal_keeps_everything() {
    for format in FORMATS {
        for (verify, stage) in [(true, SEALED), (false, "manifest.json"), (false, CLOSED)] {
            for again in [false, true] {
                let mut world = World::new(format).keep_partial(false);
                world.options.verify = verify;
                let failed = AtomicBool::new(false);
                world.on_file(move |path| {
                    let stopped = failed.load(Ordering::SeqCst);
                    if (path == stage && !stopped) || (again && stopped) {
                        failed.store(true, Ordering::SeqCst);
                        return Err(SinkError::Target(ErrorKind::StorageFull.into()));
                    }
                    Ok(())
                });
                let BackupError::DiskFull {
                    partial: Some(partial),
                    ..
                } = world.run().await.unwrap_err()
                else {
                    panic!("{stage}");
                };
                assert!(partial.exists());
                let names = world.in_target();
                assert!(names.iter().all(|n| n.contains(".partial")), "{names:?}");
                let journal = match format {
                    BackupFormat::Zip => world.target().join("backup.zip.partial.entries.jsonl"),
                    BackupFormat::Dir => partial.join("entries.jsonl"),
                };
                assert!(!fs::read(journal).unwrap().is_empty());
                if !again && stage != CLOSED {
                    assert_kept(&world, &partial, ErrorCode::Io);
                }
            }
        }
    }
}

/// The disk stays full: the manifest cannot be written either. The `.partial` is kept
/// with the journal, which tells what is in it.
#[tokio::test]
async fn partial_without_a_manifest_keeps_its_journal() {
    for (format, keep) in FORMATS.into_iter().flat_map(|f| [(f, false), (f, true)]) {
        let mut world = World::new(format).keep_partial(keep);
        world.on_file(|path| match path {
            "manifest.json" => Err(SinkError::Target(ErrorKind::StorageFull.into())),
            _ => Ok(()),
        });
        let BackupError::DiskFull {
            partial: Some(partial),
            ..
        } = world.run().await.unwrap_err()
        else {
            panic!();
        };
        let journal = match format {
            BackupFormat::Zip => world.target().join("backup.zip.partial.entries.jsonl"),
            BackupFormat::Dir => partial.join("entries.jsonl"),
        };
        assert_eq!(std::fs::read_to_string(journal).unwrap().lines().count(), 5);
        assert!(!contents(&partial).iter().any(|(n, _)| n == "manifest.json"));
    }
}

/// What was removed with its drive is still there, on the drive; that is not a clean end.
#[test]
fn only_a_path_in_an_existing_folder_is_gone() {
    let world = World::empty(BackupFormat::Dir);
    for kind in [Kind::File, Kind::Folder] {
        owned::remove(&world.target().join("x"), kind).unwrap();
        let unplugged = world.root().join("unplugged").join("x");
        owned::remove(&unplugged, kind).unwrap_err();
    }
}

/// The backup is dropped in the middle of an export, as when the program is closed.
#[tokio::test]
async fn dropped_while_an_export_runs() {
    let mut world = World::new(BackupFormat::Zip);
    world.after_export(|_| panic!("the exporter crashed"));
    let ctx = world.ctx.clone();
    let request = world.request();
    let crashed = tokio::spawn(async move { begin(request, &ctx).await.map(drop) }).await;
    assert!(crashed.is_err());
    assert_eq!(world.exporter.folders.lock().unwrap().len(), 1);
    assert!(world.in_target().is_empty());
    assert!(!world.secret_left(None));
}

/// The manifest is made of the journal: what is missing there would be missing in a
/// backup that says it is complete.
#[tokio::test]
async fn damaged_journal_does_not_make_a_finished_backup() {
    type Damage = fn(&str) -> String;
    let damages: [(Damage, usize); 6] = [
        // Torn last line, a missing line at the end and in the middle, nothing at all.
        (|text| text[..text.len() - 1].to_owned(), 4),
        (
            |text| text.lines().take(4).map(|l| format!("{l}\n")).collect(),
            4,
        ),
        (
            |text| text.lines().skip(1).map(|l| format!("{l}\n")).collect(),
            4,
        ),
        (|_| String::new(), 0),
        // Something added.
        (|text| format!("{text}x"), 5),
        // Another size, but the same length and valid JSON.
        (|text| text.replacen("\"size\":1", "\"size\":2", 1), 5),
    ];
    for format in FORMATS {
        for keep in [false, true] {
            for (damage, entries) in damages {
                let world = World::new(format).keep_partial(keep);
                let session = world.begin().await.unwrap();
                let journal = session.journal.path().to_owned();
                let text = std::fs::read_to_string(&journal).unwrap();
                assert_eq!(text.lines().count(), 5);
                std::fs::write(&journal, damage(&text)).unwrap();
                let error = finalize(session, &world.ctx).await.unwrap_err();
                let BackupError::EntryLog { partial } = error else {
                    panic!("{error:?}");
                };
                assert!(partial.to_string_lossy().ends_with(".partial"));
                assert!(world
                    .in_target()
                    .iter()
                    .all(|name| name.contains(".partial")));
                assert!(journal.exists());
                let manifest = manifest(&partial);
                assert_eq!(manifest.status, BackupStatus::Incomplete);
                assert_eq!(manifest.entries.len(), entries);
                assert_eq!(manifest.errors.last().unwrap().code, ErrorCode::Io);
                // Everything that was saved is still in it.
                let saved = contents(&partial);
                assert!(saved.iter().any(|(_, content)| content == b"second save"));
            }
        }
    }
}
