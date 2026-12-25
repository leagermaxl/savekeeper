//! Whole backups of a fake machine (SPEC-10 T-10-10, §6), on every OS.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use sk_core::model::FindingId;
use sk_system::ExportError;

use super::test_util::*;
use super::*;
use crate::{BackupStatus, ErrorCode, FindingStatus, Verification};

/// Metadata and content of every entry below a folder.
type Snapshot = BTreeMap<PathBuf, (SystemTime, Option<SystemTime>, bool, u64, String)>;

fn snapshot(dir: &Path) -> Snapshot {
    let mut entries = Snapshot::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        let hash = if meta.is_dir() {
            entries.extend(snapshot(&path));
            String::new()
        } else {
            blake3::hash(&fs::read(&path).unwrap()).to_string()
        };
        let state = (
            meta.modified().unwrap(),
            meta.created().ok(),
            meta.permissions().readonly(),
            if meta.is_dir() { 0 } else { meta.len() },
            hash,
        );
        entries.insert(path, state);
    }
    entries
}

#[tokio::test]
async fn everything_selected_is_in_the_backup() {
    for format in FORMATS {
        let mut world = World::new(format);
        let result = world.run().await.unwrap();
        let name = match format {
            BackupFormat::Zip => "backup.zip",
            BackupFormat::Dir => "backup",
        };
        assert_eq!(result.output_path, world.target().join(name));
        assert_eq!(world.in_target(), [name], "nothing else is left");
        assert_eq!(result.status, BackupStatus::Complete);

        let manifest = assert_consistent(&result.output_path);
        let id = |i: usize| world.findings[i].id.as_str().to_owned();
        let files: Vec<String> = contents(&result.output_path)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let mut expected = vec![
            format!("files/{}/a.sav", id(0)),
            format!("files/{}/readonly.cfg", id(0)),
            format!("files/{}/slot 2/b.sav", id(0)),
            format!("files/{}/.gitconfig", id(1)),
            format!("registry/{}.reg", id(2)),
            format!("registry/{}.reg", id(3)),
            "system/wifi/Wi-Fi.xml".to_owned(),
            "manifest.json".to_owned(),
            "report.html".to_owned(),
            "README.txt".to_owned(),
            "logs/backup.log".to_owned(),
        ];
        expected.sort();
        assert_eq!(files, expected);

        // The selected findings in the order of the report, without the other one.
        let ids: Vec<&FindingId> = manifest.findings.iter().map(|f| &f.id).collect();
        assert_eq!(
            ids,
            world.findings.iter().map(|f| &f.id).collect::<Vec<_>>()
        );
        assert!(manifest
            .findings
            .iter()
            .all(|f| f.status == FindingStatus::Complete));
        let set = &manifest.findings[0];
        assert_eq!(set.archive_dir, Some(format!("files/{}", id(0))));
        assert_eq!(set.stats.unwrap().file_count, 3);
        assert_eq!((&set.archive_path, set.size), (&None, None));
        let key = &manifest.findings[2];
        assert_eq!(key.archive_path, Some(format!("registry/{}.reg", id(2))));
        assert_eq!(key.size, Some("exported branch".len() as u64));
        assert!(key.archive_dir.is_none() && key.stats.is_none());

        assert_eq!(manifest.app_version, "1.2.3");
        assert_eq!(manifest.status, BackupStatus::Complete);
        assert_eq!(manifest.container.format, format);
        assert!(manifest.created_at <= manifest.finished_at);
        let verified = Verification {
            performed: true,
            ok: true,
            checked_files: 7,
            mismatches: vec![],
        };
        assert_eq!(manifest.verification, verified);

        // The entries are only in the file; the rest is the same.
        assert_eq!(manifest.entries.len(), 5, "4 files and an empty folder");
        let mut without_entries = manifest.clone();
        without_entries.entries.clear();
        let archive_bytes = result.manifest.totals.archive_bytes;
        assert!(archive_bytes > manifest.totals.archive_bytes);
        if format == BackupFormat::Zip {
            let size = fs::metadata(&result.output_path).unwrap().len();
            assert_eq!(archive_bytes, size);
        }
        without_entries.totals.archive_bytes = archive_bytes;
        assert_eq!(result.manifest, without_entries);

        // The key is in the backup and nowhere else.
        assert!(!world.secret_left(Some(&result.output_path)));
        assert!(!world.root().join("data").exists());
        assert!(world.logged().is_empty());
    }
}

/// Acceptance criterion (§8, principle P1): no source file is changed, whatever happens.
#[tokio::test]
async fn sources_are_not_changed() {
    for format in FORMATS {
        let mut world = World::empty(format);
        let pc = world.root().join("pc");
        let env = sk_testkit::materialize_profile("developer", &pc).unwrap();
        world.ctx.env = Arc::new(env);
        world.findings = vec![world.set("{HOME}")];
        world.findings.push(world.set(r"{HOME}\missing"));
        let before = snapshot(&pc);
        assert!(before.len() > 10);

        let result = world.run().await.unwrap();
        assert_consistent(&result.output_path);
        assert_eq!(result.status, BackupStatus::CompleteWithIssues);
        assert!(snapshot(&pc) == before, "a complete backup");

        // Cancelled half way, with the removal of the `.partial`.
        let cancel = world.ctx.cancel.clone();
        world.on_file(move |_| {
            cancel.cancel();
            Ok(())
        });
        assert!(world.run().await.unwrap_err().is_cancelled());
        assert!(snapshot(&pc) == before, "a cancelled backup");
        assert_eq!(world.in_target().len(), 1);
    }
}

#[tokio::test]
async fn existing_backups_are_not_replaced() {
    for format in FORMATS {
        let world = World::new(format);
        let first = world.run().await.unwrap().output_path;
        let content = contents(&first);
        let second = world.run().await.unwrap().output_path;
        let suffix = if format == BackupFormat::Zip {
            ".zip"
        } else {
            ""
        };
        assert_eq!(second, world.target().join(format!("backup (2){suffix}")));
        // What an interrupted run left is neither used nor removed.
        let stale = world.target().join(format!("backup (3){suffix}.partial"));
        fs::write(&stale, "stale").unwrap();
        let fourth = world.run().await.unwrap().output_path;
        assert_eq!(fourth, world.target().join(format!("backup (4){suffix}")));
        assert_eq!(fs::read_to_string(&stale).unwrap(), "stale");
        assert_eq!(contents(&first), content);
        assert_eq!(world.in_target().len(), 4);
        assert_consistent(&fourth);
    }
}

#[tokio::test]
async fn leftover_journal_of_a_zip_takes_the_name() {
    let world = World::new(BackupFormat::Zip);
    let journal = world.target().join("backup.zip.partial.entries.jsonl");
    fs::write(&journal, "old").unwrap();
    let output = world.run().await.unwrap().output_path;
    assert_eq!(output, world.target().join("backup (2).zip"));
    assert_eq!(fs::read_to_string(&journal).unwrap(), "old");
}

/// The final name appears while the backup is written.
#[tokio::test]
async fn name_taken_during_the_run_is_not_replaced() {
    for format in FORMATS {
        let mut world = World::new(format);
        let suffix = if format == BackupFormat::Zip {
            ".zip"
        } else {
            ""
        };
        let taken = [
            world.target().join(format!("backup{suffix}")),
            world.target().join(format!("backup (2){suffix}")),
        ];
        let (file, folder) = (taken[0].clone(), taken[1].clone());
        world.on_file(move |path| {
            if path == "manifest.json" {
                fs::write(&file, "someone else's").unwrap();
                // An empty folder could be replaced by a rename.
                fs::create_dir(&folder).unwrap();
            }
            Ok(())
        });
        let output = world.run().await.unwrap().output_path;
        assert_eq!(output, world.target().join(format!("backup (3){suffix}")));
        assert_eq!(fs::read_to_string(&taken[0]).unwrap(), "someone else's");
        assert!(names_in(&taken[1]).is_empty());
        assert_eq!(world.in_target().len(), 3);
        assert_consistent(&output);
    }
}

#[tokio::test]
async fn partial_has_no_final_name_until_the_end() {
    for format in FORMATS {
        let world = World::new(format);
        let session = world.begin().await.unwrap();
        let partial = session.partial_path().to_owned();
        assert!(partial.to_string_lossy().ends_with(".partial"));
        assert!(partial.exists());
        assert!(session.locked().is_empty());
        // Already now the key is only in the container.
        assert!(!world.secret_left(Some(&partial)));
        assert!(!world.in_target().contains(&"backup".to_owned()));
        assert!(!world.in_target().contains(&"backup.zip".to_owned()));
        finalize(session, &world.ctx).await.unwrap();
        assert!(!partial.exists());
    }
}

#[tokio::test]
async fn abort_removes_or_keeps_the_partial() {
    for format in FORMATS {
        let world = World::new(format);
        abort(world.begin().await.unwrap(), false).unwrap();
        assert!(world.in_target().is_empty());

        let session = world.begin().await.unwrap();
        let partial = session.partial_path().to_owned();
        abort(session, true).unwrap();
        assert_eq!(world.in_target().len(), 1, "no journal is left");
        let manifest = assert_consistent(&partial);
        assert_eq!(manifest.status, BackupStatus::Incomplete);
        assert_eq!(manifest.errors[0].code, ErrorCode::Cancelled);
        assert_eq!(manifest.entries.len(), 5);
    }
}

/// The engine or the window went away without ending the session.
#[tokio::test]
async fn dropped_session_cleans_up() {
    for format in FORMATS {
        let world = World::new(format);
        drop(world.begin().await.unwrap());
        assert!(world.in_target().is_empty());

        let world = world.keep_partial(true);
        drop(world.begin().await.unwrap());
        assert!(world.in_target()[0].ends_with(".partial"));
        assert!(!world.root().join("target").join("backup").exists());
    }
}

#[tokio::test]
async fn rejected_requests_write_nothing() {
    let mut world = World::new(BackupFormat::Zip);
    world.options.encryption = Some("long enough".to_owned().into());
    world.options.format = BackupFormat::Dir;
    let error = world.begin().await.unwrap_err();
    assert!(matches!(error, BackupError::Blocked { blockers } if blockers.len() == 1));

    world.options.encryption = None;
    world.ctx.cancel.cancel();
    let error = world.begin().await.unwrap_err();
    assert!(matches!(error, BackupError::Cancelled { partial: None }));
    assert!(world.in_target().is_empty());
    assert!(world.exporter.folders.lock().unwrap().is_empty());
}

#[tokio::test]
async fn messages_have_no_personal_data() {
    let mut world = World::new(BackupFormat::Zip);
    // The profile folder is named unlike the account.
    let mut env = (*world.ctx.env).clone();
    env.user_name = "maxim".to_owned();
    let app_data = world.path("{APPDATA}");
    let text = format!(
        "maxim: cannot write {}",
        app_data.join("x.txt").to_string_lossy()
    );
    world.ctx.env = Arc::new(env);
    world.after_export(move |_| {
        Err(ExportError::ProcessFailed {
            code: 5,
            stderr: text.clone(),
        })
    });
    let result = world.run().await.unwrap();
    let error = &manifest(&result.output_path).errors[0];
    assert_eq!(error.code, ErrorCode::ExportFailed);
    assert!(error.message.contains("{APPDATA}"), "{}", error.message);
    for name in ["maxim", "Users"] {
        assert!(!error.message.contains(name), "{}", error.message);
    }
    assert_eq!(result.manifest.errors[0], *error);
}

#[tokio::test]
async fn temporary_folder_is_next_to_the_partial_or_in_the_data_folder() {
    let world = World::new(BackupFormat::Dir);
    let (target, data) = (world.target(), world.root().join("data"));
    let real = |path: &Path| crate::exports::real_path(path).unwrap();

    let first = temp::create(&target, false, "backup", &data).unwrap();
    assert_eq!(first, real(&target).join("backup.tmp.partial"));
    // Never a folder that exists.
    let second = temp::create(&target, false, "backup", &data).unwrap();
    assert_eq!(second, real(&target).join("backup.tmp-2.partial"));
    assert!(!data.exists());

    let remote = temp::create(&target, true, "backup", &data).unwrap();
    assert_eq!(remote, real(&data).join("backup.tmp.partial"));
    // `reg.exe` and others do not take a long path.
    let long = temp::create(&target, false, &"n".repeat(140), &data).unwrap();
    assert_eq!(long, real(&data).join("backup.tmp-2.partial"));
}

/// A backup of files alone needs no temporary folder.
#[tokio::test]
async fn no_temporary_folder_without_need() {
    let mut world = World::new(BackupFormat::Dir);
    world.findings.truncate(2);
    let session = world.begin().await.unwrap();
    assert!(session.temp.is_none());
    abort(session, false).unwrap();

    // Without any place for it the exports fail and the files are saved.
    let mut world = World::new(BackupFormat::Dir);
    fs::write(world.root().join("file"), "").unwrap();
    world.ctx.data_dir = world.root().join("file").join("data");
    let mut request = world.request();
    request.target.name = "n".repeat(140);
    let tools = Tools {
        branches: &RegExe,
        wrap: &|sink| sink,
        keep_awake: phase_tests::fake_awake,
    };
    let session = begin_with(request, &world.ctx, &tools).await.unwrap();
    let result = finalize(session, &world.ctx).await.unwrap();
    let codes: Vec<_> = result.manifest.errors.iter().map(|e| e.code).collect();
    assert_eq!(codes, [ErrorCode::Io; 2]);
    assert_eq!(result.manifest.findings[0].status, FindingStatus::Complete);
}
