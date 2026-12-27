//! Encrypted backups (FR-10-10, SPEC-10 §4.7, T-10-12). The key derivation is fast here
//! (`FAST_WORK_FACTOR`), except in one test.

#![allow(clippy::unwrap_used)]

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
#[cfg(windows)]
use std::path::PathBuf;
use std::sync::Mutex;

use sk_core::events::Event;

use super::encrypted::Step;
use super::test_util::*;
use super::verify_tests::{after_seal, flip, partial};
use super::*;
use crate::encrypt::tests::FAST_WORK_FACTOR;
use crate::{BackupStatus, Passphrase};

const PASSPHRASE: &str = "пароль №1 hunter2";
const STEPS: [Step; 3] = [Step::Created, Step::Encrypted, Step::Checked];
const AGE: &str = "backup.zip.age";
const AGE_PARTIAL: &str = "backup.zip.age.partial";
const PLAIN: &str = "backup.zip.partial";
const README: &str = "backup.README.txt";

fn encrypted_world() -> World {
    let mut world = World::new(BackupFormat::Zip);
    world.options.encryption = Some(Passphrase::from(PASSPHRASE));
    world
}

/// A backup that calls `hook` after every step of the encryption.
async fn run_with(
    world: &World,
    hook: impl FnMut(Step) -> io::Result<()> + Send + 'static,
) -> Result<BackupResult, BackupError> {
    let mut session = world.begin().await?;
    session.on_step = Some(Box::new(hook));
    finalize(session, &world.ctx).await
}

fn decrypt(content: &[u8], passphrase: &str) -> Result<Vec<u8>, String> {
    let identity = age::scrypt::Identity::new(Passphrase::from(passphrase));
    let mut plain = Vec::new();
    age::Decryptor::new(content)
        .and_then(|d| d.decrypt(std::iter::once(&identity as _)))
        .map_err(|e| e.to_string())?
        .read_to_end(&mut plain)
        .map_err(|e| e.to_string())?;
    Ok(plain)
}

/// Checks a complete plain archive.
fn assert_plain(path: &Path) {
    let manifest = assert_consistent(path);
    assert_eq!(manifest.status, BackupStatus::Complete);
}

#[tokio::test]
async fn round_trip() {
    for verify in [true, false] {
        // Once as in the program.
        FAST_WORK_FACTOR.set(verify.then_some(2));
        let mut world = encrypted_world();
        world.options.verify = verify;
        let plain = Arc::new(Mutex::new(Vec::new()));
        let (copy, path) = (Arc::clone(&plain), partial(&world));
        let started = std::time::Instant::now();
        let result = run_with(&world, move |step| {
            if step == Step::Created {
                *copy.lock().unwrap() = fs::read(&path).unwrap();
            }
            Ok(())
        })
        .await
        .unwrap();
        println!("verify {verify}: {:?}", started.elapsed());
        FAST_WORK_FACTOR.set(Some(2));

        assert_eq!(world.in_target(), [README, AGE]);
        assert_eq!(result.output_path, world.target().join(AGE));
        assert_eq!(result.status, BackupStatus::Complete);
        assert_eq!(result.unencrypted_copy, None);
        let content = fs::read(&result.output_path).unwrap();
        assert_eq!(result.manifest.totals.archive_bytes, content.len() as u64);
        assert!(result.manifest.container.encrypted);
        let decrypted = decrypt(&content, PASSPHRASE).unwrap();
        assert!(decrypted == *plain.lock().unwrap());
        assert!(!decrypted.is_empty());
        for wrong in ["", "пароль №1 hunter3", "Пароль №1 hunter2"] {
            decrypt(&content, wrong).unwrap_err();
        }
        let opened = world.root().join("opened.zip");
        fs::write(&opened, decrypted).unwrap();
        assert_plain(&opened);
        assert!(manifest(&opened).container.encrypted);
    }
}

/// Both passes are reported from the start to the end.
#[tokio::test]
async fn both_passes_are_reported() {
    let mut world = encrypted_world();
    let mut session = world.begin().await.unwrap();
    session.on_step = None;
    while world.events.try_recv().is_ok() {}
    finalize(session, &world.ctx).await.unwrap();
    let mut seen = Vec::new();
    while let Ok(event) = world.events.try_recv() {
        if let Event::BackupProgress {
            bytes_done,
            bytes_total,
            files_done,
            current,
            ..
        } = event
        {
            if current.as_deref() == Some(AGE) {
                seen.push((bytes_done == bytes_total, files_done));
            }
        }
    }
    assert_eq!(seen, [(false, 0), (true, 1), (false, 0), (true, 1)]);
}

#[tokio::test]
async fn passphrase_is_shown_nowhere() {
    let mut world = encrypted_world();
    let session = world.begin().await.unwrap();
    let mut shown = format!("{session:?} {:?}", world.request());
    drop(session);
    let error = run_with(&world, |_| Err(ErrorKind::StorageFull.into()))
        .await
        .unwrap_err();
    shown += &format!("{error} {error:?}");
    let result = run_with(&world, |_| Ok(())).await.unwrap();
    shown += &format!("{result:?}");
    while let Ok(event) = world.events.try_recv() {
        shown += &format!("{event:?}");
    }
    shown += &fs::read_to_string(world.target().join("backup (2).README.txt")).unwrap();
    let content = decrypt(&fs::read(&result.output_path).unwrap(), PASSPHRASE).unwrap();
    let opened = world.root().join("opened.zip");
    fs::write(&opened, content).unwrap();
    for (_, content) in contents(&opened) {
        shown += &String::from_utf8_lossy(&content);
    }
    assert!(!shown.contains("№1") && shown.contains("age -d"));
}

#[tokio::test]
async fn short_passphrase_writes_nothing() {
    let mut world = encrypted_world();
    // 7 characters, 14 bytes.
    world.options.encryption = Some(Passphrase::from("секретн"));
    let error = world.begin().await.unwrap_err();
    assert!(matches!(
        error,
        BackupError::PassphraseTooShort { min_chars: 8 }
    ));
    assert!(!format!("{error} {error:?}").contains("секрет"));
    assert!(world.in_target().is_empty());
    world.options.encryption = Some(Passphrase::from("секретно"));
    abort(world.begin().await.unwrap(), false).unwrap();
}

/// The instructions tell how, but nothing about this backup.
#[tokio::test]
async fn instructions() {
    let world = encrypted_world();
    world.run().await.unwrap();
    let text = fs::read_to_string(world.target().join(README)).unwrap();
    assert!(text.starts_with('\u{feff}'));
    assert_eq!(text.matches("age -d -o backup.zip").count(), 2);
    assert!(text.contains("Без пароля") && text.contains("without the passphrase"));
    assert_eq!(text.lines().count(), text.matches("\r\n").count());
    let machine = &world.ctx.env.machine_name;
    for private in ["Game", "gitconfig", "wifi", machine, "target"] {
        assert!(!text.contains(private), "{private}");
    }
}

/// A damaged encrypted file is found, and the plain one stays as it was.
#[tokio::test]
async fn damaged_encrypted_file_is_found() {
    fn cut(path: &Path, by: u64) {
        let file = OpenOptions::new().write(true).open(path).unwrap();
        file.set_len(file.metadata().unwrap().len() - by).unwrap();
    }
    fn flip_from_end(path: &Path, at: u64) {
        flip(path, fs::metadata(path).unwrap().len() - at);
    }
    let damages: [fn(&Path); 8] = [
        |path| flip(path, 3),            // version
        |path| flip(path, 40),           // salt
        |path| flip(path, 180),          // MAC or nonce
        |path| flip_from_end(path, 500), // content
        |path| flip_from_end(path, 1),
        |path| cut(path, 1),
        |path| cut(path, fs::metadata(path).unwrap().len()),
        |path| {
            let mut file = OpenOptions::new().append(true).open(path).unwrap();
            file.write_all(b"x").unwrap();
        },
    ];
    for (i, damage) in damages.into_iter().enumerate() {
        let world = encrypted_world();
        let path = world.target().join(AGE_PARTIAL);
        let result = run_with(&world, move |step| {
            if step == Step::Encrypted {
                damage(&path);
            }
            Ok(())
        })
        .await;
        let error = result.unwrap_err();
        let BackupError::NotEncrypted { partial, .. } = error else {
            panic!("{i}: {error:?}");
        };
        assert_eq!(world.in_target(), [PLAIN], "{i}");
        assert_eq!(partial, world.target().join(PLAIN));
        assert_plain(&partial);
    }
}

/// A good encrypted file, but of something else.
#[tokio::test]
async fn plain_file_that_changed_is_found() {
    let world = encrypted_world();
    let path = partial(&world);
    let result = run_with(&world, move |step| {
        if step == Step::Created {
            let mut file = OpenOptions::new().append(true).open(&path).unwrap();
            file.write_all(b"x").unwrap();
        }
        Ok(())
    })
    .await;
    assert!(matches!(result, Err(BackupError::NotEncrypted { .. })));
    assert_eq!(world.in_target(), [PLAIN]);
}

#[tokio::test]
async fn failure_at_every_step_keeps_the_plain_backup() {
    for keep in [false, true] {
        for at in STEPS {
            let world = encrypted_world().keep_partial(keep);
            let result = run_with(&world, move |step| {
                if step == at {
                    return Err(ErrorKind::StorageFull.into());
                }
                Ok(())
            })
            .await;
            let error = result.unwrap_err();
            let BackupError::NotEncrypted {
                partial, source, ..
            } = error
            else {
                panic!("{error:?}");
            };
            assert_eq!(source.kind(), ErrorKind::StorageFull);
            assert_eq!(world.in_target(), [PLAIN]);
            assert_plain(&partial);
        }
    }
}

#[tokio::test]
async fn cancel_at_every_step() {
    for keep in [false, true] {
        for at in STEPS {
            let world = encrypted_world().keep_partial(keep);
            let cancel = world.ctx.cancel.clone();
            let result = run_with(&world, move |step| {
                if step == at {
                    cancel.cancel();
                }
                Ok(())
            })
            .await;
            let BackupError::Cancelled { partial } = result.unwrap_err() else {
                panic!();
            };
            assert_eq!(partial.is_some(), keep);
            match partial {
                Some(partial) => {
                    assert_eq!(world.in_target(), [PLAIN]);
                    assert_plain(&partial);
                }
                None => assert!(world.in_target().is_empty()),
            }
        }
        // Too late.
        let world = encrypted_world().keep_partial(keep);
        let cancel = world.ctx.cancel.clone();
        let result = run_with(&world, move |step| {
            if step == Step::Renamed {
                cancel.cancel();
            }
            Ok(())
        })
        .await;
        assert_eq!(result.unwrap().unencrypted_copy, None);
        assert_eq!(world.in_target(), [README, AGE]);
    }
}

/// What is on the disk if the program ends right after a step.
#[tokio::test]
async fn crash_at_any_step_leaves_a_complete_backup() {
    let world = encrypted_world();
    let target = world.target();
    let steps = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&steps);
    run_with(&world, move |step| {
        let names = names_in(&target);
        let expected: &[&str] = match step {
            Step::Created | Step::Encrypted | Step::Checked => &[AGE_PARTIAL, PLAIN],
            Step::Renamed => &[AGE, PLAIN],
            Step::Instructed => &[README, AGE, PLAIN],
        };
        assert_eq!(names, expected, "{step:?}");
        assert_plain(&target.join(PLAIN));
        // Whatever has the final name can be opened.
        if names.iter().any(|name| name == AGE) {
            let content = fs::read(target.join(AGE)).unwrap();
            let plain = fs::read(target.join(PLAIN)).unwrap();
            assert!(decrypt(&content, PASSPHRASE).unwrap() == plain);
        }
        seen.lock().unwrap().push(step);
        Ok(())
    })
    .await
    .unwrap();
    let steps = steps.lock().unwrap();
    assert_eq!(steps[..3], STEPS);
    assert_eq!(steps[3..], [Step::Renamed, Step::Instructed]);
}

/// Nothing that exists is replaced, and the backup and its instructions have one number.
#[tokio::test]
async fn taken_names() {
    for taken in [AGE, README, AGE_PARTIAL, PLAIN] {
        for late in [false, true] {
            if late && [AGE_PARTIAL, PLAIN].contains(&taken) {
                continue; // The backup has them itself.
            }
            let world = encrypted_world();
            let path = world.target().join(taken);
            if !late {
                fs::write(&path, "theirs").unwrap();
            }
            let theirs = path.clone();
            let result = run_with(&world, move |step| {
                if late && step == Step::Checked {
                    fs::write(&theirs, "theirs").unwrap();
                }
                Ok(())
            })
            .await
            .unwrap();
            assert!(result.output_path.ends_with("backup (2).zip.age"));
            assert_eq!(fs::read(&path).unwrap(), b"theirs");
            let mut expected = ["backup (2).README.txt", "backup (2).zip.age", taken];
            expected.sort_unstable();
            assert_eq!(world.in_target(), expected);
        }
    }
}

/// The backup is good without the instructions.
#[tokio::test]
async fn instructions_that_cannot_be_written_do_not_fail_the_backup() {
    let mut world = encrypted_world();
    let path = world.target().join(README);
    let theirs = path.clone();
    let result = run_with(&world, move |step| {
        if step == Step::Renamed {
            fs::write(&theirs, "theirs").unwrap();
        }
        Ok(())
    })
    .await
    .unwrap();
    assert_eq!(result.status, BackupStatus::Complete);
    assert_eq!(world.in_target(), [README, AGE]);
    assert_eq!(fs::read(&path).unwrap(), b"theirs");
    let logged = world.logged();
    assert!(logged.iter().any(|m| m.contains("instructions")));
}

#[tokio::test]
async fn backup_that_fails_the_verification_is_not_encrypted() {
    let mut world = encrypted_world();
    after_seal(&mut world, 1, |container| {
        let mut zip = zip::ZipArchive::new(fs::File::open(container).unwrap()).unwrap();
        let start = zip.by_index(0).unwrap().data_start().unwrap();
        drop(zip);
        flip(container, start + 3);
    });
    let result = world.run().await.unwrap();
    assert_eq!(result.status, BackupStatus::VerifyFailed);
    assert_eq!(result.output_path, partial(&world));
    assert_eq!(result.unencrypted_copy, Some(partial(&world)));
    assert_eq!(world.in_target(), [PLAIN]);
    assert!(!manifest(&result.output_path).container.encrypted);
}

/// A program that lets others read the file, but not rename or remove it.
#[cfg(windows)]
fn hold(path: PathBuf) -> (Arc<Mutex<Option<fs::File>>>, impl FnMut()) {
    use std::os::windows::fs::OpenOptionsExt;
    let holder = Arc::new(Mutex::new(None));
    let held = Arc::clone(&holder);
    let hold = move || {
        let file = OpenOptions::new().read(true).share_mode(1).open(&path);
        *held.lock().unwrap() = Some(file.unwrap());
    };
    (holder, hold)
}

#[cfg(windows)]
#[tokio::test]
async fn plain_copy_that_cannot_be_removed_is_reported() {
    let mut world = encrypted_world();
    let (holder, mut hold) = hold(partial(&world));
    let result = run_with(&world, move |step| {
        if step == Step::Renamed {
            hold();
        }
        Ok(())
    })
    .await
    .unwrap();
    assert_eq!(result.output_path, world.target().join(AGE));
    assert_eq!(result.unencrypted_copy, Some(partial(&world)));
    assert_eq!(world.in_target(), [README, AGE, PLAIN]);
    assert!(world.logged().iter().any(|m| m.contains(PLAIN)));
    let json = serde_json::to_value(&result).unwrap();
    assert!(json["unencrypted_copy"].as_str().unwrap().ends_with(PLAIN));
    assert_eq!(
        serde_json::from_value::<BackupResult>(json).unwrap(),
        result
    );
    *holder.lock().unwrap() = None;
}

#[cfg(windows)]
#[tokio::test]
async fn encrypted_file_that_cannot_be_renamed_is_kept_with_the_plain_one() {
    let world = encrypted_world();
    let (holder, mut hold) = hold(world.target().join(AGE_PARTIAL));
    let result = run_with(&world, move |step| {
        if step == Step::Checked {
            hold();
        }
        Ok(())
    })
    .await;
    let error = result.unwrap_err();
    let BackupError::Rename {
        partial: encrypted,
        unencrypted_copy,
        ..
    } = error
    else {
        panic!("{error:?}");
    };
    *holder.lock().unwrap() = None;
    assert_eq!(world.in_target(), [AGE_PARTIAL, PLAIN]);
    decrypt(&fs::read(encrypted).unwrap(), PASSPHRASE).unwrap();
    assert_plain(&unencrypted_copy.unwrap());
}

/// Acceptance criterion (§8), by hand: needs the official `age` on the `PATH`, which asks
/// for the passphrase on the console. Run it with `--ignored --nocapture` and enter
/// `проверка age 1`.
#[tokio::test]
#[ignore = "manual"]
async fn official_age_decrypts_the_backup() {
    FAST_WORK_FACTOR.set(None);
    let mut world = encrypted_world();
    world.options.encryption = Some(Passphrase::from("проверка age 1"));
    let result = world.run().await.unwrap();
    let opened = world.root().join("opened.zip");
    println!("enter the passphrase: проверка age 1");
    let status = std::process::Command::new("age")
        .args(["-d", "-o"])
        .args([&opened, &result.output_path])
        .status()
        .unwrap();
    assert!(status.success());
    assert_plain(&opened);
}
