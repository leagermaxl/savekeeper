//! `remove_stale_partial` and real sessions (SPEC-10 §4.6, T-10-16): the files of a running
//! backup are not touched, and whatever one leaves at any moment is found and removed.

#![allow(clippy::unwrap_used)]

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;

use super::encrypted::Step;
use super::test_util::*;
use super::*;
use crate::{remove_stale_partial, stale_partials, BackupStatus, Passphrase};

/// Tries to delete everything that looks like a leftover; returns how many there are.
fn attack(target: &Path) -> usize {
    let found = stale_partials(target);
    for stale in &found {
        let result = remove_stale_partial(&stale.path);
        assert!(
            matches!(&result, Err(BackupError::Cleanup { source, .. }) if source.raw_os_error() == Some(32)),
            "{stale:?}: {result:?}"
        );
    }
    found.len()
}

#[tokio::test]
async fn running_backup_survives() {
    for format in FORMATS {
        let mut world = World::new(format);
        let target = world.target();
        // With its temporary folder during the exports.
        let during_export = target.clone();
        world.after_export(move |_| {
            assert_eq!(attack(&during_export), 2);
            Ok(())
        });
        let during_files = target.clone();
        world.on_file(move |step| {
            // `<closed>` is the moment before the final name.
            if step != CLOSED {
                assert!(attack(&during_files) >= 1, "{step}");
            }
            Ok(())
        });
        let session = world.begin().await.unwrap();
        // It waits for the user.
        assert_eq!(attack(&target), 1);
        let result = finalize(session, &world.ctx).await.unwrap();
        assert_eq!(result.status, BackupStatus::Complete);
        assert_consistent(&result.output_path);
    }
}

#[tokio::test]
async fn running_encryption_survives() {
    let mut world = World::new(BackupFormat::Zip);
    world.options.encryption = Some(Passphrase::from("long enough"));
    let mut session = world.begin().await.unwrap();
    let target = world.target();
    session.on_step = Some(Box::new(move |step| {
        let expected = match step {
            Step::Created | Step::Encrypted | Step::Checked => 2,
            Step::Renamed | Step::Instructed => 1,
        };
        assert_eq!(attack(&target), expected, "{step:?}");
        Ok(())
    }));
    let result = finalize(session, &world.ctx).await.unwrap();
    assert_eq!(result.status, BackupStatus::Complete);
    assert_eq!(result.unencrypted_copy, None);
    assert_eq!(world.in_target(), ["backup.README.txt", "backup.zip.age"]);
}

/// The names a session gives to what it has not finished, without empty folders: its
/// temporary folder is empty between two exports, and then there is nothing to warn about.
fn unfinished(target: &Path) -> Vec<PathBuf> {
    let names = names_in(target).into_iter();
    names
        .filter(|name| name.ends_with(".partial"))
        .map(|name| target.join(name))
        .filter(|path| path.is_file() || !names_in(path).is_empty())
        .collect()
}

/// What is left if the process is killed now: a copy without the open files of the session.
fn crash(target: &Path, copy: &Path) {
    fs::create_dir(copy).unwrap();
    for entry in fs::read_dir(target).unwrap() {
        let entry = entry.unwrap();
        let to = copy.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            crash(&entry.path(), &to);
        } else {
            fs::write(to, fs::read(entry.path()).unwrap()).unwrap();
        }
    }
}

/// Everything unfinished in `target` is found, and nothing is left after its removal.
#[track_caller]
fn assert_removable(target: &Path) {
    let found: Vec<_> = stale_partials(target).into_iter().map(|s| s.path).collect();
    assert_eq!(found, unfinished(target));
    for path in &found {
        remove_stale_partial(path).unwrap();
    }
    assert_eq!(unfinished(target), [""; 0].map(PathBuf::from));
}

#[tokio::test]
async fn crash_at_any_moment_leaves_what_is_found() {
    for format in FORMATS {
        for verify in [true, false] {
            let mut world = World::new(format);
            world.options.verify = verify;
            let (target, root) = (world.target(), world.root().to_owned());
            let crashes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let count = Arc::clone(&crashes);
            let check = Arc::new(move |step: &str| {
                let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let copy = root.join(format!("crash-{n}"));
                crash(&target, &copy);
                assert!(!unfinished(&copy).is_empty(), "{step}");
                assert_removable(&copy);
                let empty = |name: &String| names_in(&copy.join(name)).is_empty();
                assert!(names_in(&copy).iter().all(empty), "{step}");
            });
            let on_export = Arc::clone(&check);
            world.after_export(move |_| {
                on_export("export");
                Ok(())
            });
            world.on_file(move |step| {
                check(step);
                Ok(())
            });
            world.run().await.unwrap();
            assert!(crashes.load(std::sync::atomic::Ordering::SeqCst) > 8);
        }
    }
}

/// Also after an error at any stage, with and without `keep_partial_on_cancel`.
#[tokio::test]
async fn kept_partial_is_found() {
    for format in FORMATS {
        for keep in [false, true] {
            for stage in [
                "system/",
                "registry/",
                "files/",
                "report.html",
                "manifest.json",
                SEALED,
                CLOSED,
            ] {
                for cancelled in [false, true] {
                    let mut world = World::new(format).keep_partial(keep);
                    world.on_file(move |path| match path.starts_with(stage) {
                        true if cancelled => Err(SinkError::Cancelled),
                        true => Err(SinkError::Target(ErrorKind::StorageFull.into())),
                        false => Ok(()),
                    });
                    world.run().await.unwrap_err();
                    assert!(!keep || !unfinished(&world.target()).is_empty(), "{stage}");
                    assert_removable(&world.target());
                    assert_eq!(world.in_target(), [""; 0], "{stage}");
                }
            }
            let world = World::new(format);
            abort(world.begin().await.unwrap(), keep).unwrap();
            assert_eq!(unfinished(&world.target()).len(), usize::from(keep));
            assert_removable(&world.target());
        }
    }
}

/// The rest of an `abort` that could not remove everything is still known as ours.
#[tokio::test]
async fn abort_that_fails_half_way_can_be_finished() {
    for name in ["files", "registry", "system"] {
        let world = World::new(BackupFormat::Dir);
        let session = world.begin().await.unwrap();
        let partial = session.partial_path().to_owned();
        let mut held = partial.join(name);
        while held.is_dir() {
            held = held.join(&names_in(&held)[0]);
        }
        let mut options = OpenOptions::new();
        let open = options.read(true).share_mode(1).open(&held).unwrap();
        let Err(BackupError::Cleanup { paths, .. }) = abort(session, false) else {
            panic!("{held:?}");
        };
        assert_eq!(paths, std::slice::from_ref(&partial));
        assert_eq!(names_in(&partial), ["entries.jsonl", name]);
        assert_eq!(stale_partials(&world.target()).len(), 1);
        drop(open);
        assert_removable(&world.target());
        assert_eq!(world.in_target(), [""; 0]);
    }
}

/// Without the archive nobody would find its journal, which has the names of all files.
#[tokio::test]
async fn journal_that_cannot_be_removed_keeps_its_archive() {
    let world = World::new(BackupFormat::Zip);
    let session = world.begin().await.unwrap();
    let archive = session.partial_path().to_owned();
    let journal = world.target().join("backup.zip.partial.entries.jsonl");
    let mut options = OpenOptions::new();
    // Lets the session write on, but not remove it.
    let open = options.read(true).share_mode(3).open(&journal).unwrap();
    let Err(BackupError::Cleanup { paths, .. }) = abort(session, false) else {
        panic!();
    };
    assert_eq!(paths, [archive.clone(), journal.clone()]);
    assert!(archive.exists() && journal.exists());
    drop(open);
    assert_removable(&world.target());
    assert_eq!(world.in_target(), [""; 0]);
}
