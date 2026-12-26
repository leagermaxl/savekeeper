//! Windows tests of the session: locked files, files that cannot be removed, junctions.

#![allow(clippy::unwrap_used)]

use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use sk_core::CancellationToken;

use super::test_util::*;
use super::*;
use crate::{estimate, BackupStatus, ErrorCode, FindingStatus};

const FILE_SHARE_READ: u32 = 1;

fn open_sharing(path: &Path, share: u32) -> File {
    OpenOptions::new()
        .read(true)
        .share_mode(share)
        .open(path)
        .unwrap()
}

/// Two locked files in `{APPDATA}\Game`.
fn lock_two(world: &World) -> [File; 2] {
    ["a.sav", "readonly.cfg"].map(|name| open_sharing(&world.path(r"{APPDATA}\Game").join(name), 0))
}

/// Acceptance criterion (§8): a locked file does not stop the backup, is shown with its
/// process, and is saved after the process is closed.
#[tokio::test]
async fn locked_files_are_saved_by_a_retry() {
    for format in FORMATS {
        let world = World::new(format);
        let [first, second] = lock_two(&world);
        let mut session = world.begin().await.unwrap();
        let locked = session.locked();
        assert_eq!(locked.len(), 2);
        assert!(locked
            .iter()
            .all(|l| l.processes.iter().any(|p| p.pid == std::process::id())));

        // One is closed.
        drop(first);
        let outcome = retry_locked(&mut session, &world.ctx).await.unwrap();
        let expected = RetryOutcome {
            saved: 1,
            locked: 1,
            failed: 0,
        };
        assert_eq!(outcome, expected);
        assert_eq!(session.locked().len(), 1);
        assert!(!session.locked()[0].processes.is_empty());
        assert_eq!(session.state.outcome(&world.findings[0].id).locked, 1);

        drop(second);
        let outcome = retry_locked(&mut session, &world.ctx).await.unwrap();
        assert_eq!((outcome.saved, outcome.locked), (1, 0));
        let again = retry_locked(&mut session, &world.ctx).await.unwrap();
        assert_eq!(again, RetryOutcome::default());

        let result = finalize(session, &world.ctx).await.unwrap();
        assert_eq!(result.status, BackupStatus::Complete);
        let manifest = assert_consistent(&result.output_path);
        assert!(manifest.locked.is_empty());
        assert_eq!(manifest.findings[0].status, FindingStatus::Complete);
    }
}

#[tokio::test]
async fn locked_files_are_listed_without_a_retry() {
    let world = World::new(BackupFormat::Zip);
    let holders = lock_two(&world);
    let mut session = world.begin().await.unwrap();
    // One is deleted by its program instead.
    let [first, second] = holders;
    drop(first);
    fs::remove_file(world.path(r"{APPDATA}\Game\a.sav")).unwrap();
    let outcome = retry_locked(&mut session, &world.ctx).await.unwrap();
    assert_eq!((outcome.saved, outcome.locked, outcome.failed), (0, 1, 1));
    let result = finalize(session, &world.ctx).await.unwrap();
    drop(second);
    assert_eq!(result.status, BackupStatus::CompleteWithIssues);
    let manifest = assert_consistent(&result.output_path);
    assert_eq!(manifest.locked.len(), 1);
    assert_eq!(manifest.totals.locked, 1);
    assert_eq!(manifest.errors[0].code, ErrorCode::NotFound);
    assert_eq!(manifest.findings[0].status, FindingStatus::Partial);
}

#[tokio::test]
async fn cancelled_retry_keeps_the_files_in_the_list() {
    let mut world = World::new(BackupFormat::Dir);
    let holders = lock_two(&world);
    let mut session = world.begin().await.unwrap();
    drop(holders);
    world.ctx.cancel.cancel();
    let error = retry_locked(&mut session, &world.ctx).await.unwrap_err();
    assert!(error.is_cancelled());
    assert_eq!(session.locked().len(), 2);
    assert_eq!(session.state.outcome(&world.findings[0].id).locked, 2);

    // The user goes on after all.
    world.ctx.cancel = CancellationToken::new();
    let outcome = retry_locked(&mut session, &world.ctx).await.unwrap();
    assert_eq!(outcome.saved, 2);
    let result = finalize(session, &world.ctx).await.unwrap();
    assert_consistent(&result.output_path);
}

/// After a failed write the container must not become a finished backup.
#[tokio::test]
async fn failed_write_in_a_retry_ends_the_backup() {
    for keep in [false, true] {
        let mut world = World::new(BackupFormat::Zip).keep_partial(keep);
        let full = Arc::new(Mutex::new(false));
        let is_full = Arc::clone(&full);
        world.on_file(move |path| {
            if *is_full.lock().unwrap() && path.starts_with("files/") {
                return Err(SinkError::Target(ErrorKind::StorageFull.into()));
            }
            Ok(())
        });
        let holders = lock_two(&world);
        let mut session = world.begin().await.unwrap();
        drop(holders);
        *full.lock().unwrap() = true;
        for _ in 0..2 {
            let error = retry_locked(&mut session, &world.ctx).await.unwrap_err();
            assert!(matches!(error, BackupError::DiskFull { .. }), "{error:?}");
        }
        assert_eq!(session.locked().len(), 2);
        *full.lock().unwrap() = false;
        let error = finalize(session, &world.ctx).await.unwrap_err();
        let BackupError::DiskFull { partial, .. } = error else {
            panic!("{error:?}");
        };
        assert_eq!(partial.is_some(), keep);
        assert_eq!(world.in_target().len(), usize::from(keep));
        if let Some(partial) = partial {
            assert_eq!(assert_consistent(&partial).status, BackupStatus::Incomplete);
        }
    }
}

/// A file of the export that is held open: neither the phase nor the session can remove
/// the temporary folder.
fn hold_export(world: &mut World) -> Arc<Mutex<Option<File>>> {
    let holder = Arc::new(Mutex::new(None));
    let held = Arc::clone(&holder);
    world.after_export(move |out| {
        let file = open_sharing(&out.join("Wi-Fi.xml"), FILE_SHARE_READ);
        *held.lock().unwrap() = Some(file);
        Ok(())
    });
    holder
}

#[tokio::test]
async fn temporary_folder_that_cannot_be_removed_is_reported() {
    for format in FORMATS {
        let mut world = World::new(format);
        let holder = hold_export(&mut world);
        let result = world.run().await.unwrap();
        assert_eq!(result.status, BackupStatus::CompleteWithIssues);
        // It is next to the backup, not in it.
        let manifest = assert_consistent(&result.output_path);
        let [error] = &manifest.errors[..] else {
            panic!("{:?}", manifest.errors);
        };
        assert_eq!((error.code, &error.finding_id), (ErrorCode::Io, &None));
        let source = error.source.as_ref().unwrap().as_str();
        assert!(source.ends_with("backup.tmp.partial"), "{source}");
        assert!(world
            .logged()
            .iter()
            .any(|m| m.contains("backup.tmp.partial")));
        assert!(world.target().join("backup.tmp.partial").exists());
        *holder.lock().unwrap() = None;
    }
}

/// An antivirus lets go of the file before the end.
#[tokio::test]
async fn removal_of_the_temporary_folder_is_tried_again() {
    let mut world = World::new(BackupFormat::Dir);
    let holder = hold_export(&mut world);
    let session = world.begin().await.unwrap();
    assert!(world.target().join("backup.tmp.partial").exists());
    *holder.lock().unwrap() = None;
    let result = finalize(session, &world.ctx).await.unwrap();
    assert_eq!(result.status, BackupStatus::Complete);
    assert_eq!(world.in_target(), ["backup"]);
}

#[tokio::test]
async fn cleanup_failure_of_a_cancelled_backup_is_an_error() {
    for keep in [false, true] {
        let mut world = World::new(BackupFormat::Zip).keep_partial(keep);
        let holder = hold_export(&mut world);
        let cancel = world.ctx.cancel.clone();
        world.on_file(move |path| {
            if path.starts_with("system/") {
                cancel.cancel();
                return Err(SinkError::Cancelled);
            }
            Ok(())
        });
        let error = world.run().await.unwrap_err();
        assert!(error.is_cancelled());
        let BackupError::Cleanup { paths, cause, .. } = error else {
            panic!("{error:?}");
        };
        assert_eq!(paths.len(), 1);
        assert!(paths[0].ends_with("backup.tmp.partial"));
        assert!(paths[0].join("exports").join("wifi").exists());
        let Some(BackupError::Cancelled { partial }) = cause.map(|c| *c) else {
            panic!();
        };
        if let Some(partial) = partial {
            assert_eq!(manifest(&partial).errors.len(), 2);
        }
        *holder.lock().unwrap() = None;

        // The next estimate shows it as a leftover.
        let estimate = estimate(&world.request()).unwrap();
        let stale = |w: &crate::EstimateWarning| matches!(w, crate::EstimateWarning::StalePartial { path, .. } if path.ends_with("backup.tmp.partial"));
        assert!(estimate.warnings.iter().any(stale));
    }
}

/// The folder is reported by `finalize` and then again by its cancellation.
#[tokio::test]
async fn temporary_folder_is_listed_once() {
    for lets_go in [false, true] {
        let mut world = World::new(BackupFormat::Zip).keep_partial(true);
        let holder = hold_export(&mut world);
        let held = Arc::clone(&holder);
        let cancel = world.ctx.cancel.clone();
        world.on_file(move |path| {
            if path == "manifest.json" && !cancel.is_cancelled() {
                cancel.cancel();
                if lets_go {
                    *held.lock().unwrap() = None;
                }
                return Err(SinkError::Cancelled);
            }
            Ok(())
        });
        assert!(world.run().await.unwrap_err().is_cancelled());
        *holder.lock().unwrap() = None;
        let manifest = assert_consistent(&world.target().join("backup.zip.partial"));
        let codes: Vec<_> = manifest.errors.iter().map(|e| e.code).collect();
        if lets_go {
            // Gone after all.
            assert_eq!(codes, [ErrorCode::Cancelled]);
        } else {
            assert_eq!(codes, [ErrorCode::Io, ErrorCode::Cancelled]);
        }
    }
}

/// Junctions in what the session removes are not followed.
#[tokio::test]
async fn removal_does_not_follow_links() {
    let mut world = World::new(BackupFormat::Dir);
    let outside = world.root().join("outside");
    fs::create_dir(&outside).unwrap();
    let precious = outside.join("precious");
    fs::write(&precious, "x").unwrap();
    sk_core::fs::set_attributes(&precious, 0x1).unwrap();
    let target = outside.clone();
    let partial = world.target().join("backup.partial");
    let junction = move |link: &Path| {
        let made = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(&target)
            .output()
            .unwrap();
        assert!(made.status.success());
    };
    world.after_export(move |out| {
        junction(&out.join("link"));
        junction(&partial.join("link"));
        Ok(())
    });
    abort(world.begin().await.unwrap(), false).unwrap();
    assert!(world.in_target().is_empty());
    let meta = fs::metadata(&precious).unwrap();
    assert!(meta.permissions().readonly());
}

/// Another program, such as an antivirus, reads the backup right after it is closed.
#[tokio::test]
async fn reader_of_the_closed_container_does_not_cost_the_backup() {
    for format in FORMATS {
        assert!(!is_renamed_with_a_reader(format, false).await);
        // On a busy computer the reader can let go too late, see `HELD_TOO_LONG`.
        let mut renamed = false;
        for _ in 0..5 {
            renamed = renamed || is_renamed_with_a_reader(format, true).await;
        }
        assert!(renamed);
    }
}

/// Just below the quarter of a second that the backup waits for a reader in all. A literal:
/// shorter pauses must fail the test.
const HELD_TOO_LONG: Duration = Duration::from_millis(240);

/// Whether the backup gets its final name; it is complete in any case. If the reader lets
/// go, only one that has held the file for too long is an excuse.
async fn is_renamed_with_a_reader(format: BackupFormat, lets_go: bool) -> bool {
    let mut world = World::new(format);
    let holder = Arc::new(Mutex::new(None));
    let held = Arc::clone(&holder);
    let (taken, released) = (Arc::new(OnceLock::new()), Arc::new(OnceLock::new()));
    let (take, release) = (Arc::clone(&taken), Arc::clone(&released));
    let path = match format {
        BackupFormat::Zip => world.target().join("backup.zip.partial"),
        BackupFormat::Dir => world.target().join("backup.partial/manifest.json"),
    };
    world.on_file(move |file| {
        if file == CLOSED {
            *held.lock().unwrap() = Some(open_sharing(&path, FILE_SHARE_READ));
            take.get_or_init(Instant::now);
            if lets_go {
                let (held, release) = (Arc::clone(&held), Arc::clone(&release));
                std::thread::spawn(move || {
                    // Only the last attempt of the backup comes later.
                    std::thread::sleep(Duration::from_millis(150));
                    *held.lock().unwrap() = None;
                    release.get_or_init(Instant::now);
                });
            }
        }
        Ok(())
    });
    let result = world.run().await;
    let ended = Instant::now();
    let (complete, renamed) = match result {
        Ok(result) => (result.output_path, true),
        Err(BackupError::Rename { partial, .. }) => {
            // Still held: until now.
            let until = *released.get().unwrap_or(&ended);
            let time = until.duration_since(*taken.get().unwrap());
            assert!(!lets_go || time >= HELD_TOO_LONG, "given up after {time:?}");
            (partial, false)
        }
        Err(error) => panic!("{error:?}"),
    };
    *holder.lock().unwrap() = None;
    assert_eq!(assert_consistent(&complete).status, BackupStatus::Complete);
    assert_eq!(world.in_target().len(), 1);
    renamed
}

/// The journal is cut and written on: its length is right, its content is not.
#[tokio::test]
async fn hole_in_the_journal_is_found() {
    let world = World::new(BackupFormat::Zip);
    let holders = lock_two(&world);
    let mut session = world.begin().await.unwrap();
    drop(holders);
    let journal = OpenOptions::new()
        .write(true)
        .open(session.journal.path())
        .unwrap();
    journal
        .set_len(journal.metadata().unwrap().len() - 10)
        .unwrap();
    let outcome = retry_locked(&mut session, &world.ctx).await.unwrap();
    assert_eq!(outcome.saved, 2);
    let error = finalize(session, &world.ctx).await.unwrap_err();
    let BackupError::EntryLog { partial } = error else {
        panic!("{error:?}");
    };
    assert_eq!(manifest(&partial).entries.len(), 2);
}

/// The target may be in a folder named after the user, outside the profile.
#[tokio::test]
async fn user_name_in_the_path_of_the_temporary_folder_is_not_shown() {
    for finished in [true, false] {
        let mut world = World::new(BackupFormat::Dir);
        let holder = hold_export(&mut world);
        let mut env = (*world.ctx.env).clone();
        env.user_name = "maxim".to_owned();
        world.ctx.env = Arc::new(env);
        // Without the registry no process is started.
        world.findings = world.findings.split_off(4);
        let mut request = world.request();
        request.target.parent_dir = world.target().join("Maxim").join("b");
        request.options.keep_partial_on_cancel = true;
        fs::create_dir_all(&request.target.parent_dir).unwrap();

        let session = begin(request, &world.ctx).await.unwrap();
        let backup = if finished {
            finalize(session, &world.ctx).await.unwrap().output_path
        } else {
            let partial = session.partial_path().to_owned();
            let BackupError::Cleanup { paths, .. } = abort(session, true).unwrap_err() else {
                panic!();
            };
            // The caller needs the real one.
            assert!(paths[0].ends_with(r"Maxim\b\backup.tmp.partial"));
            partial
        };
        *holder.lock().unwrap() = None;
        let source = manifest(&backup).errors[0].source.clone().unwrap();
        assert!(source.as_str().ends_with("backup.tmp.partial"));
        let files = contents(&backup);
        let (_, json) = files.iter().find(|(n, _)| n == "manifest.json").unwrap();
        let mut shown = world.logged();
        assert_eq!(shown.is_empty(), !finished);
        shown.push(String::from_utf8(json.clone()).unwrap());
        for text in shown {
            assert!(!text.to_lowercase().contains("maxim"), "{text}");
        }
    }
}

/// What the session removes later is still what it created.
#[tokio::test]
async fn files_of_the_session_cannot_be_replaced() {
    let mut world = World::new(BackupFormat::Zip);
    let target = world.target();
    let tried = Arc::new(Mutex::new(0));
    let count = Arc::clone(&tried);
    world.after_export(move |_| {
        for name in [
            "backup.tmp.partial",
            "backup.zip.partial",
            "backup.zip.partial.entries.jsonl",
        ] {
            assert!(target.join(name).exists());
            fs::rename(target.join(name), target.join("other")).unwrap_err();
            *count.lock().unwrap() += 1;
        }
        Ok(())
    });
    world.run().await.unwrap();
    assert_eq!(*tried.lock().unwrap(), 3);
    assert_eq!(world.in_target(), ["backup.zip"]);
}
