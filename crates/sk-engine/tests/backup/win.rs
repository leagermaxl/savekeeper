//! A file that another program holds open (SPEC-10 §8).

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use sk_backup::{begin, finalize, retry_locked};

use super::*;

/// Opens a file without sharing it.
fn lock(path: &Path) -> File {
    let mut options = OpenOptions::new();
    options.read(true).share_mode(0).open(path).unwrap()
}

#[tokio::test]
async fn locked_file_does_not_stop_the_backup() {
    let pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let held = lock(&pc.write(r"{APPDATA}\App\held.db", b"database"));
    let findings = [pc.set(r"{APPDATA}\App")];
    let (result, _) = run(&pc, &pc.job(), &findings, CancellationToken::new()).await;
    let result = result.unwrap();
    assert_eq!(result.status, BackupStatus::CompleteWithIssues);
    drop(held);
    let saved = contents(&result.output_path);
    assert_saved(&saved, &[&findings[0]], &["held.db"]);
    let manifest = manifest(&saved);
    assert!(manifest.verification.ok);
    assert_eq!(manifest.locked.len(), 1);
    assert_eq!(manifest.locked[0].source.as_str(), r"{APPDATA}\App\held.db");
    let pids: Vec<u32> = manifest.locked[0].processes.iter().map(|p| p.pid).collect();
    assert_eq!(pids, [std::process::id()]);
    let log = text(&saved, "logs/backup.log");
    assert!(log.contains(r"{APPDATA}\App\held.db held by: "), "{log}");
}

/// The way of the window (SPEC-11): the user closes the program and tries again.
#[tokio::test]
async fn locked_file_is_saved_by_a_retry() {
    let pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let held = lock(&pc.write(r"{APPDATA}\App\held.db", b"database"));
    let findings = [pc.set(r"{APPDATA}\App")];
    let job = pc.job();
    let context = job.context(unbounded_channel().0, CancellationToken::new());
    let request = job.request(pc.report(&findings), ids(&findings), pc.backup_target());
    let mut session = begin(request, &context).await.unwrap();
    assert_eq!(session.locked().len(), 1);
    drop(held);
    let outcome = retry_locked(&mut session, &context).await.unwrap();
    assert_eq!((outcome.saved, outcome.locked), (1, 0));
    let result = finalize(session, &context).await.unwrap();
    assert_eq!(result.status, BackupStatus::Complete);
    let saved = contents(&result.output_path);
    assert_saved(&saved, &[&findings[0]], &[]);
    let log = text(&saved, "logs/backup.log");
    assert!(log.contains("tried again: 1 saved, 0 locked"), "{log}");
}
