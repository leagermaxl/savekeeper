//! How every end of a backup is told. No backup is written here.

use std::io;

use serde_json::{json, Value};
use tempfile::TempDir;

use super::*;
use crate::test_report::report;

const ID: [&str; 3] = ["0000000000000001", "0000000000000002", "0000000000000003"];

fn io_error() -> io::Error {
    io::Error::other("the device is not ready")
}

fn stopped(error: BackupError) -> BackupResultDto {
    let target = tempfile::tempdir().unwrap();
    BackupEnded::stopped(error, target.path()).dto
}

/// The code and the arguments.
fn failure(dto: &BackupResultDto) -> (&str, Value) {
    let error = dto.error.as_ref().unwrap();
    (&error.code, json!(error.args))
}

fn finding(id: &str, status: &str) -> Value {
    json!({
        "id": id, "title": format!("Title {id}"), "category": "game_save", "status": status,
        "target": { "kind": "file", "path": "{HOME}\\save" }, "sensitivity": "none",
    })
}

/// A folder with everything in it.
fn folder(id: &str, status: &str) -> Value {
    let mut finding = finding(id, status);
    finding["target"] =
        json!({ "kind": "file_set", "root": "{HOME}\\game", "include": [], "exclude": [] });
    finding
}

fn error(finding: Option<&str>, source: Option<&str>, code: &str) -> Value {
    json!({ "finding_id": finding, "source": source, "code": code, "message": "" })
}

pub fn manifest(findings: Value, locked: Value, errors: Value) -> BackupManifest {
    let time = "2026-09-28T14:30:00Z";
    let uuid = "00000000-0000-0000-0000-000000000000";
    serde_json::from_value(json!({
        "format": BackupManifest::FORMAT, "schema_version": BackupManifest::SCHEMA_VERSION,
        "status": "complete", "backup_id": uuid, "scan_id": uuid, "app_version": "1.0.0",
        "created_at": time, "finished_at": time,
        "container": { "format": "dir", "encrypted": false, "compression_level": 1 },
        "environment": report(vec![]).environment,
        "findings": findings, "entries": [], "exports": [], "locked": locked, "errors": errors,
        "totals": { "files": 2, "bytes": 300, "archive_bytes": 100, "locked": 0, "errors": 0 },
        "verification": { "performed": true, "ok": true, "checked_files": 2, "mismatches": [] },
    }))
    .unwrap()
}

fn result(dir: &TempDir, manifest: BackupManifest, status: BackupStatus) -> BackupResult {
    BackupResult {
        output_path: dir.path().join("backup"),
        unencrypted_copy: None,
        manifest,
        status,
    }
}

#[test]
fn a_finished_backup() {
    let dir = tempfile::tempdir().unwrap();
    let findings = json!([
        finding(ID[0], "complete"),
        finding(ID[1], "partial"),
        finding(ID[2], "failed")
    ]);
    let mut manifest = manifest(findings, json!([]), json!([]));
    let finished = |manifest: &BackupManifest, status| {
        BackupEnded::finished(result(&dir, manifest.clone(), status))
    };
    let ended = finished(&manifest, BackupStatus::Complete);
    let path = dir.path().join("backup");
    assert_eq!(
        ended.dto,
        BackupResultDto {
            path: Some(shown(&path)),
            verified: true,
            findings: 2,
            bytes: 300,
            ..empty(BackupOutcome::Complete)
        }
    );
    assert_eq!(ended.output(), Some(&*path));
    assert_eq!(ended.report(), None, "nobody has written it");

    std::fs::create_dir(&path).unwrap();
    std::fs::write(path.join(REPORT), "").unwrap();
    let ended = finished(&manifest, BackupStatus::CompleteWithIssues);
    assert_eq!(ended.dto.outcome, BackupOutcome::WithIssues);
    assert_eq!(ended.report(), Some(path.join(REPORT)));
    let ended = finished(&manifest, BackupStatus::VerifyFailed);
    assert_eq!(ended.dto.outcome, BackupOutcome::VerifyFailed);
    assert_eq!(ended.report(), None);

    let drivers = |status: &str| {
        let export = json!({ "finding_id": ID[0], "exporter_id": "drivers", "params": {},
            "files": [], "status": status, "elevated": true });
        vec![serde_json::from_value(export).unwrap()]
    };
    manifest.container.format = BackupFormat::Zip;
    manifest.verification.ok = false;
    manifest.exports = drivers("elevation_denied");
    let dto = finished(&manifest, BackupStatus::Complete).dto;
    assert!(dto.drivers_missing && !dto.verified && !dto.has_report);
    manifest.exports = drivers("complete");
    let dto = finished(&manifest, BackupStatus::Complete).dto;
    assert!(!dto.drivers_missing);
}

#[test]
fn an_unencrypted_copy_can_be_shown() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("backup.zip.partial");
    let mut result = result(
        &dir,
        manifest(json!([]), json!([]), json!([])),
        BackupStatus::Complete,
    );
    result.unencrypted_copy = Some(copy.clone());
    let ended = BackupEnded::finished(result);
    let name = ended.dto.unencrypted_copy.clone().unwrap();
    assert_eq!(ended.left(&name), Some(&*copy));
    // Only what is left, and not whatever the page asks for.
    assert_eq!(ended.left(&shown(dir.path())), None);
}

#[test]
fn what_is_not_saved() {
    let findings = json!([
        finding(ID[0], "partial"),
        finding(ID[1], "complete"),
        finding(ID[2], "skipped"),
    ]);
    let locked = json!([{ "finding_id": ID[0], "source": "{HOME}\\a", "processes": [] }]);
    let errors = json!([
        error(None, None, "io"),
        error(Some(ID[2]), Some("{HOME}\\c"), "not_found"),
        error(Some(ID[0]), Some("{HOME}\\b"), "access_denied"),
        error(Some(ID[0]), Some("{HOME}\\d"), "access_denied"),
        error(None, Some("{HOME}\\e"), "cancelled"),
    ]);
    let (rows, total) = not_saved(&manifest(findings, locked, errors));
    let row = |finding: Option<&str>, title: &str, code, files: u64| NotSavedDto {
        finding: finding.map(|id| serde_json::from_value(json!(id)).unwrap()),
        title: title.to_owned(),
        code,
        files,
        maybe_folders: files > 0,
    };
    let title = |id: &str| format!("Title {id}");
    assert_eq!(
        rows,
        [
            row(Some(ID[0]), &title(ID[0]), ErrorCode::AccessDenied, 3),
            row(Some(ID[2]), &title(ID[2]), ErrorCode::NotFound, 0),
            row(None, "", ErrorCode::Io, 0),
            row(None, r"{HOME}\e", ErrorCode::Cancelled, 0),
        ]
    );
    assert_eq!(total, 4);
}

/// One error may stand for a whole folder: then it is not «1 file».
#[test]
fn how_much_is_not_saved() {
    let game = r"{HOME}\game";
    let locked = |file: &str| json!({ "finding_id": ID[0], "source": file, "processes": [] });
    let denied = |path: &str| error(Some(ID[0]), Some(path), "access_denied");
    let all = json!([]);
    for (locked, errors, files, maybe_folders) in [
        (json!([locked(r"{HOME}\game\a")]), all.clone(), 1, false),
        (all.clone(), json!([denied(r"{HOME}\game\sub")]), 1, true),
        (
            json!([locked(r"{HOME}\game\a"), locked(r"{HOME}\game\b")]),
            json!([denied(r"{HOME}\game\sub")]),
            3,
            true,
        ),
        // The root of the finding: nobody knows what is in it.
        (all.clone(), json!([denied(game)]), 0, false),
        (
            json!([locked(r"{HOME}\game\a")]),
            json!([denied(game)]),
            0,
            false,
        ),
        // An export or a registry key.
        (
            all.clone(),
            json!([error(Some(ID[0]), None, "export_failed")]),
            0,
            false,
        ),
    ] {
        let (rows, _) = not_saved(&manifest(json!([folder(ID[0], "partial")]), locked, errors));
        assert_eq!(
            (rows[0].files, rows[0].maybe_folders),
            (files, maybe_folders)
        );
    }
}

/// A backup without its name or its encryption is not complete either.
#[test]
fn losses_of_a_backup_under_its_temporary_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = manifest(
        json!([finding(ID[0], "partial"), finding(ID[1], "failed")]),
        json!([{ "finding_id": ID[0], "source": "{HOME}\\a", "processes": [] }]),
        json!([error(Some(ID[1]), None, "export_failed")]),
    );
    let rename = |manifest: &BackupManifest| BackupError::Rename {
        partial: dir.path().to_owned(),
        unencrypted_copy: None,
        manifest: Box::new(manifest.clone()),
        source: io_error(),
    };
    let codes =
        |dto: &BackupResultDto| -> Vec<_> { dto.not_saved.iter().map(|row| row.code).collect() };
    let lost = [ErrorCode::Locked, ErrorCode::ExportFailed];

    std::fs::write(dir.path().join(REPORT), "").unwrap();
    let ended = BackupEnded::stopped(rename(&manifest), dir.path());
    assert_eq!(ended.dto.outcome, BackupOutcome::NotRenamed);
    assert_eq!(codes(&ended.dto), lost);
    assert_eq!((ended.dto.not_saved_total, ended.dto.findings), (2, 1));
    assert_eq!(ended.dto.bytes, 300);
    assert_eq!(ended.report(), Some(dir.path().join(REPORT)));

    manifest.container.format = BackupFormat::Zip;
    manifest.container.encrypted = true;
    let dto = stopped(rename(&manifest));
    assert!(dto.archive && !dto.has_report);
    let dto = stopped(BackupError::Cleanup {
        paths: vec![],
        source: io_error(),
        cause: Some(Box::new(BackupError::NotEncrypted {
            partial: dir.path().to_owned(),
            manifest: Box::new(manifest),
            source: io_error(),
        })),
    });
    assert_eq!(dto.outcome, BackupOutcome::NotEncrypted);
    assert_eq!(codes(&dto), lost);
    assert!(!dto.encrypted && !dto.verified);
}

#[test]
fn a_long_list_is_cut() {
    let findings: Vec<_> = (0..130)
        .map(|n| finding(&format!("{n:016x}"), "failed"))
        .collect();
    let errors: Vec<_> = (0..130)
        .map(|n| error(Some(&format!("{n:016x}")), None, "export_failed"))
        .collect();
    let (rows, total) = not_saved(&manifest(json!(findings), json!([]), json!(errors)));
    assert_eq!((rows.len(), total), (100, 130));
    assert_eq!(rows[0].files, 0);
}

#[test]
fn a_backup_that_has_failed() {
    let partial = PathBuf::from("backup.zip.partial");
    let because = json!({ "error": "the device is not ready" });
    let kept = Some("backup.zip.partial");
    for (error, code, args, path) in [
        (
            BackupError::DiskFull {
                required_bytes: 5000,
                partial: Some(partial.clone()),
                source: io_error(),
            },
            "backup_disk_full",
            json!({ "required": "5000" }),
            kept,
        ),
        (
            BackupError::TargetLost {
                partial: Some(partial.clone()),
                source: io_error(),
            },
            "backup_write_failed",
            because.clone(),
            kept,
        ),
        (
            BackupError::Unverified {
                partial: partial.clone(),
                source: io_error(),
            },
            "backup_unverified",
            because.clone(),
            kept,
        ),
        (
            BackupError::EntryLog {
                partial: partial.clone(),
            },
            "backup_list_damaged",
            json!({}),
            kept,
        ),
        (
            BackupError::Blocked { blockers: vec![] },
            "backup_blocked",
            json!({}),
            None,
        ),
        (
            BackupError::PassphraseTooShort { min_chars: 8 },
            "passphrase_required",
            json!({}),
            None,
        ),
        (
            BackupError::NotStalePartial {
                path: partial.clone(),
            },
            "scan_internal",
            json!({}),
            None,
        ),
    ] {
        let dto = stopped(error);
        assert_eq!(dto.outcome, BackupOutcome::Failed);
        assert_eq!(failure(&dto), (code, args));
        assert_eq!(dto.path.as_deref(), path);
        assert_eq!(dto.unencrypted_copy, None);
    }
}

#[test]
fn a_drive_that_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let error = || BackupError::Target {
        path: dir.path().to_owned(),
        source: io_error(),
    };
    let ended = BackupEnded::stopped(error(), &dir.path().join("gone"));
    assert_eq!(failure(&ended.dto), ("backup_drive_gone", json!({})));
    let ended = BackupEnded::stopped(error(), dir.path());
    assert_eq!(failure(&ended.dto).0, "backup_write_failed");
}

/// The backup is there and complete, but not as it was asked for.
#[test]
fn a_backup_under_its_temporary_name() {
    let because = json!({ "error": "the device is not ready" });
    let plain = PathBuf::from("backup.zip.partial");
    let dto = stopped(BackupError::NotEncrypted {
        partial: plain.clone(),
        manifest: Box::new(manifest(json!([]), json!([]), json!([]))),
        source: io_error(),
    });
    assert_eq!(dto.outcome, BackupOutcome::NotEncrypted);
    assert_eq!(failure(&dto), ("backup_not_encrypted", because.clone()));
    assert_eq!(dto.path, Some(shown(&plain)));
    assert_eq!(dto.unencrypted_copy, Some(shown(&plain)));

    let dto = stopped(BackupError::Rename {
        partial: PathBuf::from("backup.zip.age.partial"),
        unencrypted_copy: Some(plain.clone()),
        manifest: Box::new(manifest(json!([]), json!([]), json!([]))),
        source: io_error(),
    });
    assert_eq!(dto.outcome, BackupOutcome::NotRenamed);
    assert_eq!(failure(&dto), ("backup_not_renamed", because));
    assert_eq!(dto.path.as_deref(), Some("backup.zip.age.partial"));
    assert_eq!(dto.unencrypted_copy, Some(shown(&plain)));
}

#[test]
fn files_that_could_not_be_removed() {
    let left = PathBuf::from("target/backup.tmp");
    let cleanup = |cause: Option<BackupError>| BackupError::Cleanup {
        paths: vec![left.clone()],
        source: io_error(),
        cause: cause.map(Box::new),
    };
    let target = tempfile::tempdir().unwrap();
    let cancelled = BackupError::Cancelled { partial: None };
    let ended = BackupEnded::stopped(cleanup(Some(cancelled)), target.path());
    assert_eq!(ended.dto.outcome, BackupOutcome::Cancelled);
    assert_eq!(ended.dto.error, None);
    assert_eq!(ended.dto.leftovers, [shown(&left)]);
    assert_eq!(ended.left(&shown(&left)), Some(&*left));

    let list = BackupError::EntryLog {
        partial: PathBuf::from("backup.partial"),
    };
    let dto = stopped(cleanup(Some(list)));
    assert_eq!(failure(&dto).0, "backup_list_damaged");
    assert_eq!(dto.leftovers.len(), 1);
}
