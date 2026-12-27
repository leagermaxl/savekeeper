//! A backup that is written but not encrypted or not renamed still tells what is missing in it
//! (SPEC-10 §4.1).

#![allow(clippy::unwrap_used)]

use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::Mutex;

use super::encrypted::Step;
use super::test_util::*;
use super::*;
use crate::{BackupManifest, BackupStatus, ErrorCode, Passphrase};

/// Others may read and, if `share` says so, more.
fn hold(path: &Path, share: u32) -> File {
    let mut options = OpenOptions::new();
    options.read(true).share_mode(share).open(path).unwrap()
}

/// A backup with a locked file and a finding whose folder is gone.
fn world(format: BackupFormat) -> (World, File) {
    let mut world = World::new(format);
    let locked = hold(&world.path(r"{APPDATA}\Game\a.sav"), 0);
    let gone = world.set(r"{HOME}\gone");
    world.findings.push(gone);
    (world, locked)
}

/// The manifest of the error is the one that was written, and has both losses.
fn assert_lost(error: &BackupManifest, written: &BackupManifest) {
    assert_eq!(error.status, BackupStatus::CompleteWithIssues);
    assert_eq!(error.status, written.status);
    assert_eq!(error.findings, written.findings);
    assert_eq!(error.locked, written.locked);
    assert_eq!(error.errors, written.errors);
    assert_eq!(error.locked.len(), 1);
    assert_eq!(error.locked[0].source.as_str(), r"{APPDATA}\Game\a.sav");
    let gone = |e: &crate::ManifestError| {
        e.code == ErrorCode::NotFound
            && e.source
                .as_ref()
                .is_some_and(|it| it.as_str() == r"{HOME}\gone")
    };
    assert!(error.errors.iter().any(gone), "{:?}", error.errors);
}

#[tokio::test]
async fn a_backup_that_cannot_be_renamed() {
    for (format, held) in [
        (BackupFormat::Zip, "backup.zip.partial"),
        (BackupFormat::Dir, "backup.partial/manifest.json"),
    ] {
        let (mut world, _locked) = world(format);
        let path = world.target().join(held);
        let holder = Mutex::new(None);
        world.on_file(move |file| {
            if file == CLOSED {
                *holder.lock().unwrap() = Some(hold(&path, 1));
            }
            Ok(())
        });
        let error = world.run().await.unwrap_err();
        let BackupError::Rename {
            partial, manifest, ..
        } = error
        else {
            panic!("{error:?}");
        };
        assert_lost(&manifest, &assert_consistent(&partial));
    }
}

#[tokio::test]
async fn a_backup_that_is_not_encrypted_or_keeps_its_temporary_name() {
    for at in [Step::Encrypted, Step::Checked] {
        let (mut world, _locked) = world(BackupFormat::Zip);
        world.options.encryption = Some(Passphrase::from("hunter2 hunter2"));
        let encrypted = world.target().join("backup.zip.age.partial");
        let mut held = Vec::new();
        let mut session = world.begin().await.unwrap();
        session.on_step = Some(Box::new(move |step| match step {
            Step::Encrypted if at == step => Err(ErrorKind::StorageFull.into()),
            Step::Checked => {
                held.push(hold(&encrypted, 1));
                Ok(())
            }
            _ => Ok(()),
        }));
        let (plain, manifest) = match finalize(session, &world.ctx).await.unwrap_err() {
            BackupError::NotEncrypted {
                partial, manifest, ..
            } if at == Step::Encrypted => (partial, manifest),
            BackupError::Rename {
                partial,
                unencrypted_copy,
                manifest,
                ..
            } if at == Step::Checked => {
                let size = fs::metadata(partial).unwrap().len();
                assert_eq!(manifest.totals.archive_bytes, size);
                (unencrypted_copy.unwrap(), manifest)
            }
            error => panic!("{error:?}"),
        };
        assert_lost(&manifest, &assert_consistent(&plain));
    }
}
