//! Damaged `zip` archives (FR-10-09, SPEC-10 T-10-11, §6).

#![allow(clippy::unwrap_used)]

use std::fs::{self, OpenOptions};
use std::sync::Mutex;

use super::test_util::*;
use super::verify_tests::*;
use super::*;
use crate::BackupStatus;

/// Where the directory of a `zip` starts.
fn directory(container: &Path) -> u64 {
    let zip = zip::ZipArchive::new(fs::File::open(container).unwrap()).unwrap();
    zip.central_directory_start()
}

/// A name in the directory of the archive that nobody wrote, and so one that is missing.
#[tokio::test]
async fn renamed_entry_of_a_zip_is_found() {
    let mut world = World::new(BackupFormat::Zip);
    after_seal(&mut world, 1, |container| {
        replace_all(container, b"Wi-Fi.xml", b"Wi-Fu.xml");
    });
    let manifest = run_damaged(&world).await;
    let expected = ["", "system/wifi/Wi-Fi.xml", "system/wifi/Wi-Fu.xml"];
    assert_eq!(mismatched(&manifest), expected);
    assert_untouched(&world);
}

/// Checks that a damaged archive was left as it is, with the list of its files.
fn assert_untouched(world: &World) {
    let names = ["backup.zip.partial", "backup.zip.partial.entries.jsonl"];
    assert_eq!(world.in_target(), names);
    let journal = fs::read_to_string(world.target().join(names[1])).unwrap();
    assert!(journal.lines().count() >= 5);
}

#[tokio::test]
async fn duplicate_name_in_a_zip_is_found() {
    let mut world = World::new(BackupFormat::Zip);
    world.write(r"{APPDATA}\Game\c.sav", "third save");
    after_seal(&mut world, 1, |container| {
        replace_all(container, b"/c.sav", b"/a.sav");
    });
    let manifest = run_damaged(&world).await;
    let id = world.findings[0].id.as_str();
    let (first, second) = (format!("files/{id}/a.sav"), format!("files/{id}/c.sav"));
    let found = mismatched(&manifest);
    assert_eq!(found[0], "");
    // The one that is missing, the one with the content of another, the name used twice.
    assert_eq!(found.iter().filter(|p| **p == second).count(), 1);
    assert!(manifest
        .verification
        .mismatches
        .iter()
        .any(|m| m.archive_path == first && m.expected_blake3.is_none()));
    assert_untouched(&world);
}

#[tokio::test]
async fn damaged_directory_of_a_zip_is_found() {
    // Signature, version, flags, time, CRC, the first letter of a name, the end of the
    // archive.
    for at in [0, 6, 8, 12, 16, 46, u64::MAX] {
        let mut world = World::new(BackupFormat::Zip);
        let damaged = Arc::new(Mutex::new(Vec::new()));
        let content = Arc::clone(&damaged);
        after_seal(&mut world, 1, move |container| {
            let length = fs::metadata(container).unwrap().len();
            // 22 bytes: number of entries in the last record.
            flip(
                container,
                (directory(container).saturating_add(at)).min(length - 12),
            );
            *content.lock().unwrap() = fs::read(container).unwrap();
        });
        let manifest = run_damaged(&world).await;
        assert_eq!(mismatched(&manifest)[0], "", "{at}");
        assert_untouched(&world);
        let left = fs::read(partial(&world)).unwrap();
        assert!(left == *damaged.lock().unwrap(), "nothing is written to it");
    }
}

#[tokio::test]
async fn truncated_zip_is_found() {
    for keep in [false, true] {
        for cut in [1, 30, 1000] {
            let mut world = World::new(BackupFormat::Zip).keep_partial(keep);
            after_seal(&mut world, 1, move |container| {
                let file = OpenOptions::new().write(true).open(container).unwrap();
                file.set_len(file.metadata().unwrap().len() - cut).unwrap();
            });
            let manifest = run_damaged(&world).await;
            // The directory and all files; an empty folder has no hash; the report, README
            // and the log.
            assert_eq!(mismatched(&manifest).len(), 1 + 7 + 1 + 3);
            assert_eq!(manifest.verification.checked_files, 7);
            assert_untouched(&world);
        }
    }
}

/// Every byte from the directory on counts, also those that this program does not use.
#[tokio::test]
async fn damaged_directory_after_the_manifest_is_found() {
    // Signature, versions, flags, time, disk number, attributes, extra field, and from the
    // end: the zip end record.
    let extra = 46 + "system/wifi/Wi-Fi.xml".len() as u64;
    for at in [0, 4, 6, 8, 9, 12, 34, 35, 36, 38, extra, extra + 5] {
        let mut world = World::new(BackupFormat::Zip);
        after_seal(&mut world, 2, move |container| {
            flip(container, directory(container) + at);
        });
        let manifest = run_damaged(&world).await;
        assert_eq!(mismatched(&manifest), ["manifest.json"], "{at}");
        assert_untouched(&world);
    }
    for from_end in [1, 6, 10, 18, 22] {
        let mut world = World::new(BackupFormat::Zip);
        after_seal(&mut world, 2, move |container| {
            flip(container, fs::metadata(container).unwrap().len() - from_end);
        });
        let manifest = run_damaged(&world).await;
        assert_eq!(mismatched(&manifest), ["manifest.json"], "{from_end}");
        assert_untouched(&world);
    }
}

/// Programs that read an archive from its start use the headers before the files.
#[tokio::test]
async fn damaged_local_header_is_found() {
    // Signature, version, flags, method, time, date, CRC, sizes, the name.
    for at in [0, 4, 6, 7, 8, 10, 12, 14, 18, 22, 26, 30] {
        let mut world = World::new(BackupFormat::Zip);
        let path = paths(&world)[0].clone();
        let damaged = path.clone();
        after_seal(&mut world, 1, move |container| {
            let mut zip = zip::ZipArchive::new(fs::File::open(container).unwrap()).unwrap();
            let start = zip.by_name(&damaged).unwrap().header_start();
            drop(zip);
            flip(container, start + at);
        });
        let manifest = run_damaged(&world).await;
        assert_eq!(mismatched(&manifest), [&path], "{at}");
        assert_written(&world, &manifest);
    }
}

/// The directory is damaged after it was read back, before the manifest is added.
#[tokio::test]
async fn directory_damaged_before_the_manifest_is_added_is_found() {
    for keep in [false, true] {
        let world = World::new(BackupFormat::Zip).keep_partial(keep);
        let mut session = world.begin().await.unwrap();
        let container = partial(&world);
        session.before_manifest = Some(Box::new(move || {
            flip(&container, directory(&container) + 6);
        }));
        let result = finalize(session, &world.ctx).await.unwrap();
        assert_eq!(result.status, BackupStatus::VerifyFailed);
        assert_eq!(result.output_path, partial(&world));
        assert_eq!(mismatched(&result.manifest), [""]);
        assert_untouched(&world);
        assert_eq!(contents(&result.output_path).len(), 7 + 3);
    }
}

/// A sector that cannot be read may still be in the page cache.
#[cfg(windows)]
#[tokio::test]
async fn bad_sector_is_not_read_from_the_cache() {
    use crate::verify::raw_file::tests::{FAIL_FIRST_READ, FAIL_UNCACHED};
    const CRC: i32 = 23;
    const DEVICE: i32 = 1117;
    const UNSUPPORTED: [i32; 3] = [1, 50, 87];
    for format in FORMATS {
        for time in [1, 2] {
            for (injected, codes) in [
                (&FAIL_UNCACHED, &[CRC, DEVICE][..]),
                (&FAIL_FIRST_READ, &[CRC, DEVICE]),
                (&FAIL_UNCACHED, &UNSUPPORTED),
                (&FAIL_FIRST_READ, &UNSUPPORTED),
            ] {
                for code in codes {
                    let mut world = World::new(format);
                    let code = *code;
                    after_seal(&mut world, time, move |_| injected.set(Some(code)));
                    let result = world.run().await;
                    assert_eq!(injected.take(), None, "nothing was read");
                    if UNSUPPORTED.contains(&code) {
                        let result = result.unwrap();
                        assert!(assert_consistent(&result.output_path).verification.ok);
                        continue;
                    }
                    if let Ok(result) = &result {
                        // One file of a folder.
                        assert_eq!((format, time), (BackupFormat::Dir, 1));
                        assert_eq!(result.status, BackupStatus::VerifyFailed);
                        let mismatch = &result.manifest.verification.mismatches[0];
                        assert_eq!(mismatch.actual_blake3, None);
                    } else {
                        let error = result.unwrap_err();
                        assert!(matches!(&error, BackupError::Unverified { source, .. }
                            if source.raw_os_error() == Some(code)));
                    }
                    assert!(partial(&world).exists());
                    let names = world.in_target();
                    assert!(names.iter().all(|n| n.contains(".partial")), "{names:?}");
                }
            }
        }
    }
}

/// Another program locks the archive: it cannot be read, but nothing is known to be wrong.
#[cfg(windows)]
#[tokio::test]
async fn unreadable_container_is_kept() {
    for keep in [false, true] {
        let mut world = World::new(BackupFormat::Zip).keep_partial(keep);
        let lock = Arc::new(Mutex::new(None));
        let held = Arc::clone(&lock);
        after_seal(&mut world, 1, move |container| {
            let file = fs::File::open(container).unwrap();
            file.lock().unwrap();
            *held.lock().unwrap() = Some(file);
        });
        let error = world.run().await.unwrap_err();
        let BackupError::Unverified { partial: kept, .. } = error else {
            panic!("{error:?}");
        };
        *lock.lock().unwrap() = None;
        assert_eq!(kept, partial(&world));
        assert_untouched(&world);
        assert_eq!(contents(&kept).len(), 7 + 3);
    }
}
