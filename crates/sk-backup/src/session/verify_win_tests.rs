//! Verification of a folder while other programs hold its files, and links in it (SPEC-10
//! T-10-11). Windows only.

#![allow(clippy::unwrap_used)]

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::test_util::*;
use super::verify_tests::*;
use super::*;
use crate::{BackupStatus, Verification};
use sk_testkit::in_time;

/// Holds a file of the container, so that nobody can open it.
fn hold(path: &Path) -> fs::File {
    let mut options = OpenOptions::new();
    options.read(true).share_mode(0).open(path).unwrap()
}

/// A file of a folder that cannot be opened is a mismatch.
#[tokio::test]
async fn unreadable_file_of_a_folder_is_found() {
    let mut world = World::new(BackupFormat::Dir);
    let path = paths(&world)[3].clone();
    let lock = Arc::new(Mutex::new(None));
    let (held, locked) = (Arc::clone(&lock), path.clone());
    after_seal(&mut world, 1, move |container| {
        *held.lock().unwrap() = Some(hold(&container.join(&locked)));
    });
    let manifest = run_damaged(&world).await;
    *lock.lock().unwrap() = None;
    assert_eq!(mismatched(&manifest), [&path]);
    assert_eq!(manifest.verification.mismatches[0].actual_blake3, None);
    assert_written(&world, &manifest);
}

/// An antivirus holds a file for longer than a moment.
#[tokio::test]
async fn file_held_for_a_while_is_read_by_a_retry() {
    let mut world = World::new(BackupFormat::Dir);
    world.options.retry_locked = crate::RetryPolicy {
        attempts: 100,
        delays_ms: vec![100],
    };
    let path = paths(&world)[0].clone();
    after_seal(&mut world, 1, move |container| {
        let file = hold(&container.join(&path));
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(600));
            drop(file);
        });
    });
    let result = world.run().await.unwrap();
    assert_eq!(result.status, BackupStatus::Complete);
    assert!(assert_consistent(&result.output_path).verification.ok);
}

#[tokio::test]
async fn cancellation_ends_the_wait_for_a_held_file() {
    in_time(Duration::from_secs(1), cancel_while_a_file_is_held).await;
}

/// The time from the cancellation to the end of the backup.
async fn cancel_while_a_file_is_held() -> Duration {
    let mut world = World::new(BackupFormat::Dir).keep_partial(true);
    world.options.retry_locked = crate::RetryPolicy {
        attempts: 1,
        delays_ms: vec![60_000],
    };
    let path = paths(&world)[0].clone();
    let cancel = world.ctx.cancel.clone();
    let cancelled = Arc::new(Mutex::new(None));
    let at = Arc::clone(&cancelled);
    let lock = Arc::new(Mutex::new(None));
    let held = Arc::clone(&lock);
    after_seal(&mut world, 1, move |container| {
        *held.lock().unwrap() = Some(hold(&container.join(&path)));
        let (cancel, at) = (cancel.clone(), Arc::clone(&at));
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            *at.lock().unwrap() = Some(Instant::now());
            cancel.cancel();
        });
    });
    let error = world.run().await.unwrap_err();
    let elapsed = cancelled.lock().unwrap().unwrap().elapsed();
    assert!(matches!(error, BackupError::Cancelled { .. }), "{error:?}");
    *lock.lock().unwrap() = None;
    let manifest = manifest(&partial(&world));
    assert_eq!(manifest.status, BackupStatus::Incomplete);
    assert_eq!(manifest.verification, Verification::default());
    elapsed
}

/// The files can be read through a junction, but they are not in the backup.
#[tokio::test]
async fn folder_replaced_by_a_junction_is_found() {
    let mut world = World::new(BackupFormat::Dir);
    let outside = world.root().join("outside");
    after_seal(&mut world, 1, move |container| {
        let folder = container.join("system").join("wifi");
        fs::rename(&folder, &outside).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&folder, &outside])
            .output()
            .unwrap();
        assert!(made.status.success());
    });
    let manifest = run_damaged(&world).await;
    assert_eq!(mismatched(&manifest), ["system/wifi"]);
    assert!(manifest.errors.is_empty());
}
