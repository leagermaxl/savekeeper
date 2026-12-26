//! Verification of whole backups (FR-10-09, SPEC-10 T-10-11, §6).

#![allow(clippy::unwrap_used)]

use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use sk_core::events::{BackupPhase, Event};
use sk_testkit::in_time;

use super::test_util::*;
use super::*;
use crate::verify::MAX_LISTED;
use crate::{BackupManifest, BackupStatus, ErrorCode, Verification};

pub(super) fn partial(world: &World) -> PathBuf {
    world.target().join(match world.options.format {
        BackupFormat::Zip => "backup.zip.partial",
        BackupFormat::Dir => "backup.partial",
    })
}

/// Calls `change` with the container after it is finished for the `time`th time: first
/// without the manifest, then with it.
pub(super) fn after_seal(
    world: &mut World,
    time: usize,
    change: impl Fn(&Path) + Send + Sync + 'static,
) {
    let container = partial(world);
    let count = AtomicUsize::new(0);
    world.on_file(move |path| {
        if path == SEALED && count.fetch_add(1, Ordering::SeqCst) + 1 == time {
            change(&container);
        }
        Ok(())
    });
}

/// Changes one byte in place, as a bad disk does.
pub(super) fn flip(path: &Path, at: u64) {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    let mut byte = [0];
    file.seek(SeekFrom::Start(at)).unwrap();
    file.read_exact(&mut byte).unwrap();
    file.seek(SeekFrom::Start(at)).unwrap();
    file.write_all(&[byte[0] ^ 1]).unwrap();
}

/// Flips a byte in the content of the file `name` of a container.
fn flip_in(container: &Path, name: &str) {
    if container.is_dir() {
        let path = container.join(name);
        sk_core::fs::set_attributes(&path, 0).unwrap();
        return flip(&path, 1);
    }
    let mut zip = zip::ZipArchive::new(fs::File::open(container).unwrap()).unwrap();
    let start = zip.by_name(name).unwrap().data_start().unwrap();
    drop(zip);
    flip(container, start + 3);
}

pub(super) fn replace_all(path: &Path, from: &[u8], to: &[u8]) {
    let content = fs::read(path).unwrap();
    let mut file = OpenOptions::new().write(true).open(path).unwrap();
    for at in 0..content.len() - from.len() {
        if content[at..].starts_with(from) {
            file.seek(SeekFrom::Start(at as u64)).unwrap();
            file.write_all(to).unwrap();
        }
    }
}

/// Paths in the container of a file, a key saved by a program, one saved by the backup
/// itself and an export.
pub(super) fn paths(world: &World) -> [String; 4] {
    let id = |i: usize| world.findings[i].id.as_str().to_owned();
    [
        format!("files/{}/slot 2/b.sav", id(0)),
        format!("registry/{}.reg", id(2)),
        format!("registry/{}.reg", id(3)),
        "system/wifi/Wi-Fi.xml".to_owned(),
    ]
}

/// Runs a backup that must not pass, and returns its manifest.
pub(super) async fn run_damaged(world: &World) -> BackupManifest {
    let result = world.run().await.unwrap();
    assert_eq!(result.status, BackupStatus::VerifyFailed);
    assert_eq!(result.manifest.status, BackupStatus::VerifyFailed);
    assert_eq!(result.output_path, partial(world));
    assert!(result.output_path.exists());
    // Nothing has the final name.
    let names = world.in_target();
    assert!(names.iter().all(|n| n.contains(".partial")), "{names:?}");
    let verification = &result.manifest.verification;
    assert!(verification.performed && !verification.ok);
    assert!(!verification.mismatches.is_empty());
    result.manifest
}

/// Checks that the manifest in the kept container is the returned one.
pub(super) fn assert_written(world: &World, returned: &BackupManifest) {
    let mut written = manifest(&partial(world));
    assert!(!written.entries.is_empty());
    written.entries.clear();
    written.totals.archive_bytes = returned.totals.archive_bytes;
    assert_eq!(written, *returned);
    assert_eq!(world.in_target().len(), 1, "the journal is not needed");
}

pub(super) fn mismatched(manifest: &BackupManifest) -> Vec<&str> {
    let mismatches = &manifest.verification.mismatches;
    mismatches.iter().map(|m| m.archive_path.as_str()).collect()
}

/// No manifest is in the container before the verification is over, and adding it does
/// not touch what was verified.
#[tokio::test]
async fn manifest_is_added_after_the_verification() {
    for format in FORMATS {
        let mut world = World::new(format);
        let container = partial(&world);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        world.on_file(move |path| {
            if [SEALED, "manifest.json"].contains(&path) {
                let content = if container.is_dir() {
                    Vec::new()
                } else {
                    fs::read(&container).unwrap()
                };
                log.lock()
                    .unwrap()
                    .push((path.to_owned(), contents(&container), content));
            }
            Ok(())
        });
        let output = world.run().await.unwrap().output_path;
        let seen = seen.lock().unwrap();
        let stages: Vec<&str> = seen.iter().map(|(path, ..)| path.as_str()).collect();
        assert_eq!(stages, [SEALED, "manifest.json", SEALED]);
        let has_manifest = |i: usize| seen[i].1.iter().any(|(name, _)| name == "manifest.json");
        assert_eq!([0, 1, 2].map(has_manifest), [false, false, true]);
        assert!(assert_consistent(&output).verification.ok);
        if format == BackupFormat::Zip {
            let start = {
                let zip = zip::ZipArchive::new(std::io::Cursor::new(&seen[0].2)).unwrap();
                zip.central_directory_start() as usize
            };
            let written = fs::read(&output).unwrap();
            assert!(written[..start] == seen[0].2[..start]);
            // Also those that are not in the directory.
            let records = written
                .windows(13 + 4)
                .filter(|w| w.starts_with(b"manifest.json"))
                .count();
            assert_eq!(records, 2, "one record and its line in the directory");
        }
    }
}

#[tokio::test]
async fn without_verification_the_manifest_does_not_claim_it() {
    for format in FORMATS {
        let mut world = World::new(format);
        world.options.verify = false;
        let sealed = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&sealed);
        world.on_file(move |path| {
            count.fetch_add(usize::from(path == SEALED), Ordering::SeqCst);
            Ok(())
        });
        let result = world.run().await.unwrap();
        let manifest = assert_consistent(&result.output_path);
        assert_eq!(manifest.status, BackupStatus::Complete);
        assert_eq!(manifest.verification, Verification::default());
        assert_eq!(result.manifest.verification, Verification::default());
        assert_eq!(sealed.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn flipped_byte_is_found() {
    for format in FORMATS {
        for i in 0..4 {
            let mut world = World::new(format);
            let path = paths(&world)[i].clone();
            let damaged = path.clone();
            after_seal(&mut world, 1, move |container| flip_in(container, &damaged));
            let manifest = run_damaged(&world).await;
            assert_eq!(mismatched(&manifest), [&path]);
            let mismatch = &manifest.verification.mismatches[0];
            assert_eq!(mismatch.expected_blake3.as_ref().unwrap().len(), 64);
            assert_ne!(mismatch.expected_blake3, mismatch.actual_blake3);
            if format == BackupFormat::Dir {
                let read = fs::read(partial(&world).join(&path)).unwrap();
                let hash = blake3::hash(&read).to_hex().to_string();
                assert_eq!(mismatch.actual_blake3, Some(hash));
            }
            assert_eq!(manifest.verification.checked_files, 7);
            assert_written(&world, &manifest);
        }
    }
}

#[tokio::test]
async fn missing_files_of_a_folder_are_found() {
    let mut world = World::new(BackupFormat::Dir);
    let [file, reg, _, export] = paths(&world);
    let empty = format!("files/{}/empty", world.findings[0].id.as_str());
    let missing = [file, reg, export, empty.clone()];
    let removed = missing.clone();
    after_seal(&mut world, 1, move |container| {
        for path in &removed[..3] {
            fs::remove_file(container.join(path)).unwrap();
        }
        fs::remove_dir(container.join(&removed[3])).unwrap();
        fs::write(container.join("files/foreign"), "x").unwrap();
    });
    let manifest = run_damaged(&world).await;
    let mut found = mismatched(&manifest);
    found.sort_unstable();
    let mut expected: Vec<&str> = missing.iter().map(String::as_str).collect();
    expected.sort_unstable();
    assert_eq!(found, expected);
    for mismatch in &manifest.verification.mismatches {
        assert_eq!(mismatch.actual_blake3, None);
        let in_manifest = missing[..3].contains(&mismatch.archive_path);
        assert_eq!(mismatch.expected_blake3.is_some(), in_manifest);
    }
    assert_eq!(manifest.errors.len(), 1, "the foreign file");
    assert_written(&world, &manifest);
}

/// Files that Windows or another program puts into the folder harm nothing.
#[tokio::test]
async fn foreign_files_of_a_folder_are_reported() {
    let mut world = World::new(BackupFormat::Dir);
    let id = world.findings[0].id.as_str().to_owned();
    let foreign = [
        "desktop.ini".to_owned(),
        format!("files/{id}/Thumbs.db"),
        // Only the journal of the backup itself is ignored.
        "system/entries.jsonl".to_owned(),
        "new folder/x".to_owned(),
    ];
    let added = foreign.clone();
    after_seal(&mut world, 1, move |container| {
        fs::create_dir(container.join("new folder")).unwrap();
        for path in &added {
            fs::write(container.join(path), "x").unwrap();
        }
    });
    let result = world.run().await.unwrap();
    assert_eq!(result.output_path, world.target().join("backup"));
    assert_eq!(result.status, BackupStatus::CompleteWithIssues);
    let written = manifest(&result.output_path);
    assert_eq!(written.status, BackupStatus::CompleteWithIssues);
    assert!(written.verification.ok);
    assert!(written.verification.mismatches.is_empty());
    assert_eq!(written.errors, result.manifest.errors);
    assert_eq!(written.totals.errors, 4);
    for path in &foreign {
        let named = |e: &&crate::ManifestError| e.message.ends_with(path.as_str());
        let error = written.errors.iter().find(named).unwrap();
        assert_eq!((error.code, &error.finding_id), (ErrorCode::Io, &None));
        assert!(result.output_path.join(path).exists());
    }
}

#[tokio::test]
async fn lists_of_differences_are_limited() {
    let mut world = World::empty(BackupFormat::Dir);
    let count = MAX_LISTED + 5;
    for i in 0..count {
        world.write(&format!(r"{{APPDATA}}\Many\{i}"), "x");
    }
    world.findings = vec![world.set(r"{APPDATA}\Many")];
    let id = world.findings[0].id.as_str().to_owned();
    after_seal(&mut world, 1, move |container| {
        let folder = container.join("files").join(&id);
        for i in 0..count {
            fs::rename(folder.join(i.to_string()), folder.join(format!("{i}.x"))).unwrap();
        }
    });
    let manifest = run_damaged(&world).await;
    assert_eq!(mismatched(&manifest).len(), MAX_LISTED);
    let errors = &manifest.errors;
    assert_eq!(errors.len(), MAX_LISTED + 2);
    assert!(errors[MAX_LISTED].message.starts_with("5 more files"));
    assert!(errors[MAX_LISTED + 1]
        .message
        .contains(" 5 more differences"));
    assert_written(&world, &manifest);
}

/// The manifest that says that all is well is damaged itself.
#[tokio::test]
async fn damaged_manifest_is_replaced() {
    for format in FORMATS {
        let mut world = World::new(format);
        after_seal(&mut world, 2, |container| {
            flip_in(container, "manifest.json")
        });
        let returned = run_damaged(&world).await;
        assert_eq!(mismatched(&returned), ["manifest.json"]);
        assert_written(&world, &returned);
        assert_eq!(assert_consistent(&partial(&world)).entries.len(), 5);
        if format == BackupFormat::Zip {
            let written = fs::read(partial(&world)).unwrap();
            let records = written.windows(13).filter(|w| *w == b"manifest.json");
            assert_eq!(records.count(), 2, "the damaged one is gone");
        }
    }
}

/// The journal changes between the verification and the manifest.
#[tokio::test]
async fn changed_journal_is_found_after_the_verification() {
    for format in FORMATS {
        let mut world = World::new(format);
        let journal = match format {
            BackupFormat::Zip => world.target().join("backup.zip.partial.entries.jsonl"),
            BackupFormat::Dir => partial(&world).join("entries.jsonl"),
        };
        world.on_file(move |path| {
            if path == "manifest.json" {
                replace_all(&journal, b"\"size\":1", b"\"size\":2");
            }
            Ok(())
        });
        let error = world.run().await.unwrap_err();
        assert!(matches!(error, BackupError::EntryLog { .. }), "{error:?}");
        let kept = manifest(&partial(&world));
        assert_eq!(kept.status, BackupStatus::Incomplete);
        assert_eq!(kept.verification, Verification::default());
    }
}

#[tokio::test]
async fn cancelled_verification_ends_like_any_other_phase() {
    for format in FORMATS {
        for keep in [false, true] {
            in_time(Duration::from_secs(5), async || {
                let mut world = World::new(format).keep_partial(keep);
                let cancel = world.ctx.cancel.clone();
                let cancelled_at = Arc::new(OnceLock::new());
                let at = Arc::clone(&cancelled_at);
                after_seal(&mut world, 1, move |_| {
                    at.get_or_init(Instant::now);
                    cancel.cancel();
                });
                let BackupError::Cancelled { partial: kept } = world.run().await.unwrap_err()
                else {
                    panic!();
                };
                let elapsed = cancelled_at.get().unwrap().elapsed();
                assert_eq!(kept, keep.then(|| partial(&world)));
                assert_eq!(world.in_target().len(), usize::from(keep));
                if let Some(kept) = kept {
                    let manifest = assert_consistent(&kept);
                    assert_eq!(manifest.status, BackupStatus::Incomplete);
                    assert_eq!(manifest.verification, Verification::default());
                    assert_eq!(manifest.errors[0].code, ErrorCode::Cancelled);
                }
                elapsed
            })
            .await;
        }
    }
}

/// Once the manifest is in the container, the backup is finished.
#[tokio::test]
async fn cancellation_after_the_manifest_comes_too_late() {
    for format in FORMATS {
        let mut world = World::new(format);
        let cancel = world.ctx.cancel.clone();
        after_seal(&mut world, 2, move |_| cancel.cancel());
        let result = world.run().await.unwrap();
        assert!(assert_consistent(&result.output_path).verification.ok);
    }
}

#[tokio::test]
async fn progress_counts_the_files_again() {
    for format in FORMATS {
        let mut world = World::new(format);
        let session = world.begin().await.unwrap();
        while world.events.try_recv().is_ok() {}
        let totals = finalize(session, &world.ctx).await.unwrap().manifest.totals;
        let mut done = Vec::new();
        let phase = BackupPhase::Verify;
        assert_eq!(
            world.events.try_recv().unwrap(),
            Event::BackupPhaseStarted { phase }
        );
        while let Ok(Event::BackupProgress {
            bytes_done,
            bytes_total,
            files_done,
            files_total,
            current,
        }) = world.events.try_recv()
        {
            assert_eq!((bytes_total, files_total), (totals.bytes, totals.files));
            assert!(!current.unwrap().contains("Users"));
            done.push((files_done, bytes_done));
        }
        assert_eq!(done.len(), 7);
        assert!(done.is_sorted() && done[0].0 == 1);
        assert_eq!(done[6], (totals.files, totals.bytes));
    }
}
