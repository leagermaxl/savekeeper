//! `BackupPhaseStarted`, the point after which a backup cannot be cancelled, and the
//! request that keeps the computer awake (SPEC-10 §4.3, T-10-15).

#![allow(clippy::unwrap_used)]

use std::cell::Cell;
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;
use std::task::{Context, Waker};

use sk_core::events::BackupPhase::{self, *};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::encrypted::Step;
use super::test_util::*;
use super::verify_tests::after_seal;
use super::*;
use crate::{BackupStatus, Passphrase};

thread_local! {
    /// Requests of this thread that are not dropped yet.
    static AWAKE: Cell<u32> = const { Cell::new(0) };
    /// The next requests fail.
    static NO_AWAKE: Cell<bool> = const { Cell::new(false) };
}

struct Awake;

impl Drop for Awake {
    fn drop(&mut self) {
        AWAKE.set(AWAKE.get() - 1);
    }
}

/// `Tools::keep_awake` of all session tests: the real state is shared by the whole machine.
pub(super) fn fake_awake() -> io::Result<Box<dyn Send>> {
    if NO_AWAKE.get() {
        return Err(io::Error::other("no power for anna-k@example.com"));
    }
    AWAKE.set(AWAKE.get() + 1);
    Ok(Box::new(Awake))
}

/// Every way to end a backup: format, verification, encryption.
const KINDS: [(BackupFormat, bool, bool); 6] = [
    (BackupFormat::Zip, true, false),
    (BackupFormat::Zip, false, false),
    (BackupFormat::Dir, true, false),
    (BackupFormat::Dir, false, false),
    (BackupFormat::Zip, true, true),
    (BackupFormat::Zip, false, true),
];

fn world((format, verify, encrypted): (BackupFormat, bool, bool)) -> World {
    let mut world = World::new(format);
    world.options.verify = verify;
    world.options.encryption = encrypted.then(|| Passphrase::from("long enough"));
    world
}

/// The phases of `finalize`.
fn last_phases((_, verify, encrypted): (BackupFormat, bool, bool)) -> Vec<BackupPhase> {
    let mut phases = Vec::new();
    if verify {
        phases.push(Verify);
    }
    if encrypted {
        phases.extend([Encrypt, CheckEncrypted]);
    }
    phases.push(Finish);
    phases
}

/// The phases reported so far, checking that every progress is in its own phase.
fn phases(events: &mut UnboundedReceiver<Event>) -> Vec<BackupPhase> {
    let mut phases = Vec::new();
    let mut done = 0;
    while let Ok(event) = events.try_recv() {
        match event {
            Event::BackupPhaseStarted { phase } => {
                if phase > Files {
                    done = 0;
                }
                phases.push(phase);
            }
            Event::BackupProgress {
                bytes_done,
                current,
                ..
            } => {
                let current = current.unwrap();
                let expected = match phases.last().unwrap() {
                    Exports => current == "wifi",
                    Registry => current.starts_with("HKCU"),
                    Files => current.starts_with('{'),
                    Verify => true,
                    Encrypt | CheckEncrypted => current == "backup.zip.age",
                    Finish => false,
                };
                assert!(expected, "{current} in {phases:?}");
                assert!(bytes_done >= done, "{phases:?}");
                done = bytes_done;
            }
            _ => {}
        }
    }
    phases
}

#[tokio::test]
async fn every_phase_is_reported_in_order() {
    for kind in KINDS {
        let mut world = world(kind);
        let session = world.begin().await.unwrap();
        assert_eq!(phases(&mut world.events), [Exports, Registry, Files]);
        finalize(session, &world.ctx).await.unwrap();
        assert_eq!(phases(&mut world.events), last_phases(kind), "{kind:?}");
    }
}

#[tokio::test]
async fn skipped_phases_are_not_reported() {
    // Findings of a world: a set and a file, two keys, an export.
    for (findings, expected) in [
        (0..2, &[Files, Verify, Finish][..]),
        (2..4, &[Registry, Verify, Finish]),
        (4..5, &[Exports, Verify, Finish]),
        (1..3, &[Registry, Files, Verify, Finish]),
        (0..0, &[Verify, Finish]),
    ] {
        for format in FORMATS {
            let mut world = World::new(format);
            world.findings = world.findings[findings.clone()].to_vec();
            world.run().await.unwrap();
            assert_eq!(phases(&mut world.events), expected);
        }
    }

    // Without locked files there is nothing to try again.
    let mut world = World::new(BackupFormat::Zip);
    let mut session = world.begin().await.unwrap();
    phases(&mut world.events);
    retry_locked(&mut session, &world.ctx).await.unwrap();
    world.ctx.cancel.cancel();
    finalize(session, &world.ctx).await.unwrap_err();
    assert_eq!(phases(&mut world.events), []);
}

#[cfg(windows)]
#[tokio::test]
async fn every_retry_reports_the_files_again() {
    use std::os::windows::fs::OpenOptionsExt;

    for kind in KINDS {
        let mut world = world(kind);
        let mut options = std::fs::OpenOptions::new();
        let locked = options.read(true).share_mode(0);
        let locked = locked.open(world.path(r"{APPDATA}\Game\a.sav")).unwrap();
        let mut session = world.begin().await.unwrap();
        assert_eq!(phases(&mut world.events), [Exports, Registry, Files]);
        let outcome = retry_locked(&mut session, &world.ctx).await.unwrap();
        assert_eq!(outcome.locked, 1);
        assert_eq!(phases(&mut world.events), [Files]);
        drop(locked);
        retry_locked(&mut session, &world.ctx).await.unwrap();
        assert_eq!(phases(&mut world.events), [Files]);
        let result = finalize(session, &world.ctx).await.unwrap();
        assert_eq!(result.status, BackupStatus::Complete);
        assert_eq!(phases(&mut world.events), last_phases(kind));
    }
}

/// Also such a backup cannot be cancelled in the end, and it is not encrypted.
#[tokio::test]
async fn failed_verification_ends_with_one_finish() {
    for kind in KINDS.into_iter().filter(|(_, verify, _)| *verify) {
        // Found by the verification, and by the check of the manifest.
        for time in [1, 2] {
            let mut world = world(kind);
            let cancel = world.ctx.cancel.clone();
            after_seal(&mut world, time, move |container| {
                let file = match container.is_dir() {
                    true if time == 1 => container.join("README.txt"),
                    true => container.join("manifest.json"),
                    false => container.to_owned(),
                };
                let size = std::fs::metadata(&file).unwrap().len();
                super::verify_tests::flip(&file, size - 1);
                if time == 2 {
                    cancel.cancel();
                }
            });
            let result = world.run().await.unwrap();
            assert_eq!(result.status, BackupStatus::VerifyFailed);
            let seen = phases(&mut world.events);
            assert_eq!(seen, [Exports, Registry, Files, Verify, Finish]);
        }
    }
}

/// Checks the only things a backup may leave: all of it, or nothing.
fn assert_whole(world: &World, result: Result<BackupResult, BackupError>, finished: bool) {
    let names = world.in_target();
    match result {
        Ok(result) => {
            assert!(finished);
            assert_eq!(result.status, BackupStatus::Complete);
            assert_eq!(result.manifest.status, BackupStatus::Complete);
            assert_eq!(result.unencrypted_copy, None);
            let name = result.output_path.file_name().unwrap().to_str().unwrap();
            if name.ends_with(".age") {
                assert_eq!(names, ["backup.README.txt", name]);
            } else {
                assert_eq!(names, [name]);
                let manifest = assert_consistent(&result.output_path);
                assert_eq!(manifest.status, BackupStatus::Complete);
            }
        }
        Err(error) => {
            assert!(!finished, "{error:?}");
            assert!(matches!(error, BackupError::Cancelled { partial: None }));
            assert!(names.is_empty(), "{names:?}");
        }
    }
}

/// Cancelled right before the last check, and at the first moment after `Finish`.
#[tokio::test]
async fn finish_is_the_point_of_no_return() {
    for kind in KINDS {
        for late in [false, true] {
            let mut world = world(kind);
            let events = std::mem::replace(&mut world.events, unbounded_channel().1);
            let events = Arc::new(Mutex::new((events, Vec::new())));
            let seen = Arc::clone(&events);
            let cancel = world.ctx.cancel.clone();
            let is_last_check = if kind.2 { "checked" } else { "manifest.json" };
            let step = Arc::new(move |step: &str| {
                let (events, seen) = &mut *seen.lock().unwrap();
                while let Ok(event) = events.try_recv() {
                    if let Event::BackupPhaseStarted { phase } = event {
                        seen.push(phase);
                    }
                }
                let now = match late {
                    true => seen.contains(&Finish),
                    false => step == is_last_check,
                };
                if now {
                    cancel.cancel();
                }
            });
            let on_file = Arc::clone(&step);
            world.on_file(move |path| {
                on_file(path);
                Ok(())
            });
            let mut session = world.begin().await.unwrap();
            session.on_step = Some(Box::new(move |at| {
                step(if at == Step::Checked { "checked" } else { "" });
                Ok(())
            }));
            let result = finalize(session, &world.ctx).await;
            assert!(world.ctx.cancel.is_cancelled(), "{kind:?}");
            assert_eq!(result.is_ok(), late, "{kind:?}");
            assert_whole(&world, result, late);
            let (events, seen) = &mut *events.lock().unwrap();
            assert_eq!(seen.contains(&Finish), late);
            // Nothing more is reported after it.
            assert!(!phases_only(events).contains(&Finish));
        }
    }
}

fn phases_only(events: &mut UnboundedReceiver<Event>) -> Vec<BackupPhase> {
    let mut phases = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let Event::BackupPhaseStarted { phase } = event {
            phases.push(phase);
        }
    }
    phases
}

/// Another thread cancels after every event in turn, as the window does: however the race
/// ends, `Finish` tells whether there is a backup.
#[tokio::test]
async fn cancellation_after_any_event_leaves_all_or_nothing() {
    for kind in KINDS {
        for nth in 1.. {
            let mut world = world(kind);
            let mut events = std::mem::replace(&mut world.events, unbounded_channel().1);
            let cancel = world.ctx.cancel.clone();
            let window = std::thread::spawn(move || {
                let (mut count, mut finished) = (0, false);
                while let Some(event) = events.blocking_recv() {
                    count += 1;
                    let phase = Finish;
                    finished |= event == Event::BackupPhaseStarted { phase };
                    if count == nth {
                        cancel.cancel();
                    }
                }
                (count, finished)
            });
            let result = world.run().await;
            // The last sender: the other thread ends.
            world.ctx.events = unbounded_channel().0;
            let (count, finished) = window.join().unwrap();
            assert_whole(&world, result, finished);
            if count < nth {
                assert!(finished, "it was not cancelled");
                break;
            }
        }
    }
}

#[tokio::test]
async fn computer_is_kept_awake_until_the_end() {
    for kind in KINDS {
        let mut world = world(kind);
        world.on_file(|step| {
            assert_eq!(AWAKE.get(), 1, "{step}");
            Ok(())
        });
        let mut session = world.begin().await.unwrap();
        session.on_step = Some(Box::new(|step| {
            assert_eq!(AWAKE.get(), 1, "{step:?}");
            Ok(())
        }));
        // While the user is asked.
        assert_eq!(AWAKE.get(), 1);
        retry_locked(&mut session, &world.ctx).await.unwrap();
        assert_eq!(AWAKE.get(), 1);
        finalize(session, &world.ctx).await.unwrap();
        assert_eq!(AWAKE.get(), 0);

        for keep in [false, true] {
            let session = world.begin().await.unwrap();
            assert_eq!(AWAKE.get(), 1);
            abort(session, keep).unwrap();
            assert_eq!(AWAKE.get(), 0);
        }
        drop(world.begin().await.unwrap());
        assert_eq!(AWAKE.get(), 0);
    }
}

#[tokio::test]
async fn computer_may_sleep_after_a_failure() {
    for stage in ["files/", "manifest.json"] {
        let mut world = World::new(BackupFormat::Zip);
        world.on_file(move |path| match path.starts_with(stage) {
            true => Err(SinkError::Target(ErrorKind::StorageFull.into())),
            false => Ok(()),
        });
        world.run().await.unwrap_err();
        assert_eq!(AWAKE.get(), 0);
    }

    // The caller goes away in the middle of an export.
    let world = World::new(BackupFormat::Zip);
    let mut begin = Box::pin(world.begin());
    let mut context = Context::from_waker(Waker::noop());
    assert!(begin.as_mut().poll(&mut context).is_pending());
    assert_eq!(AWAKE.get(), 1);
    drop(begin);
    assert_eq!(AWAKE.get(), 0);
    assert!(world.in_target().is_empty());
}

#[test]
fn computer_may_sleep_after_a_panic() {
    let mut world = World::new(BackupFormat::Zip);
    world.on_file(|_| {
        assert_eq!(AWAKE.get(), 1);
        panic!("a test of a panic");
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let run = || runtime.block_on(world.run());
    assert!(catch_unwind(AssertUnwindSafe(run)).is_err());
    assert_eq!(AWAKE.get(), 0);
}

/// Only the log tells it, without personal data.
#[tokio::test]
async fn backup_does_not_need_the_request() {
    NO_AWAKE.set(true);
    for format in FORMATS {
        let mut world = World::new(format);
        let result = world.run().await.unwrap();
        assert_eq!(result.status, BackupStatus::Complete);
        assert!(result.manifest.errors.is_empty());
        while let Ok(event) = world.events.try_recv() {
            let quiet = matches!(
                event,
                Event::BackupPhaseStarted { .. } | Event::BackupProgress { .. }
            );
            assert!(quiet, "{event:?}");
        }
        let files = contents(&result.output_path);
        let (_, log) = files.iter().find(|(n, _)| n == "logs/backup.log").unwrap();
        let log = String::from_utf8_lossy(log);
        assert!(log.contains("may go to sleep during the backup: no power for"));
        assert!(!log.contains("anna-k"));
    }
}

#[test]
fn real_request_can_be_made() {
    drop(keep_awake().unwrap());
}
