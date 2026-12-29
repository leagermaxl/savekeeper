use std::fs;
use std::io;
use std::path::PathBuf;

use async_trait::async_trait;
use sk_backup::{BackupManifest, EstimateBlocker, ExportRunner, FsLimitSubject};
use sk_core::config::Config;
use sk_core::model::{
    Category, CollectorToggles, EnvironmentSnapshot, Finding, LlmMode, ScanOptionsSnapshot,
    Sensitivity, Target, Totals,
};
use sk_core::registry::MemRegistry;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask, MockBroker};
use sk_system::{ExportError, ExportResult};
use tempfile::TempDir;

use super::*;

/// Runs until it is cancelled.
struct Endless;

#[async_trait]
impl ExportRunner for Endless {
    async fn run(
        &self,
        _: &str,
        _: &serde_json::Value,
        _: &Path,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        cancel.cancelled().await;
        Err(ExportError::Cancelled)
    }

    fn elevated_task(&self, _: &str, _: &Path) -> Option<ElevatedTask> {
        None
    }

    async fn elevated_result(
        &self,
        _: &str,
        _: &Path,
        _: ElevatedOutcome,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        unreachable!("no elevated task")
    }
}

fn finding(title: &str, default_selected: bool) -> Finding {
    let target = Target::SystemExport {
        exporter_id: title.to_owned(),
        params: serde_json::json!({}),
    };
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::AppConfig,
        app: None,
        title: title.to_owned(),
        evidence: vec![],
        stats: None,
        sensitivity: Sensitivity::None,
        score: None,
        default_selected,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

fn report() -> ScanReport {
    let started_at = time::OffsetDateTime::UNIX_EPOCH;
    ScanReport {
        schema_version: ScanReport::SCHEMA_VERSION,
        scan_id: "11111111-2222-3333-4444-555555555555".parse().unwrap(),
        app_version: "1.0.0".to_owned(),
        started_at,
        finished_at: started_at,
        environment: EnvironmentSnapshot::from_env(&Environment::fake(Path::new("/fake"))),
        options: ScanOptionsSnapshot {
            roots: vec![],
            collectors: CollectorToggles::default(),
            llm: LlmMode::Off,
            max_depth: None,
            drives: None,
            exclude_digest: None,
        },
        findings: vec![finding("one", true), finding("two", false)],
        unknown_summaries: vec![],
        issues: vec![],
        totals: Totals::default(),
        owner: None,
    }
}

/// Of an empty backup.
fn manifest() -> BackupManifest {
    let report = report();
    serde_json::from_value(serde_json::json!({
        "format": BackupManifest::FORMAT, "schema_version": BackupManifest::SCHEMA_VERSION,
        "status": "complete", "backup_id": report.scan_id, "scan_id": report.scan_id,
        "app_version": "1.0.0", "created_at": "2026-09-28T14:30:00Z",
        "finished_at": "2026-09-28T14:30:00Z", "environment": report.environment,
        "container": { "format": "zip", "encrypted": true, "compression_level": 1 },
        "findings": [], "entries": [], "exports": [], "locked": [], "errors": [],
        "totals": { "files": 0, "bytes": 0, "archive_bytes": 0, "locked": 0, "errors": 0 },
        "verification": { "performed": false, "ok": false, "checked_files": 0, "mismatches": [] },
    }))
    .unwrap()
}

fn target(parent_dir: &Path) -> BackupTarget {
    BackupTarget {
        parent_dir: parent_dir.to_owned(),
        name: "backup".to_owned(),
    }
}

fn job(dir: &TempDir) -> BackupJob {
    let env = Environment::fake(&dir.path().join("pc"));
    BackupJob::new(Arc::new(Config::default()), dir.path().join("data"), env)
        .with_registry(Arc::new(MemRegistry::new()))
        .with_elevation(Arc::new(MockBroker::new()))
        .with_exporters(Arc::new(Endless))
}

#[test]
fn selection() {
    let report = report();
    let ids: Vec<FindingId> = report.findings.iter().map(|f| f.id.clone()).collect();
    let titles = |select: &str| super::select(&report, Path::new(select)).map(|s| s.len());
    assert_eq!(titles("default").unwrap(), 1);
    assert_eq!(titles("all").unwrap(), 2);
    assert!(titles("no-such-file.txt").is_err());

    let text = format!("\u{feff}# saved\r\n\r\n  {} \r\n", ids[1].as_str());
    let selected = select_ids(&report, &text).unwrap();
    assert!(selected.iter().eq([&ids[1]]));

    let error = select_ids(&report, "0000\n").unwrap_err().to_string();
    assert!(error.contains("0000"), "{error}");

    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("ids.txt");
    fs::write(&empty, "# nothing\n").unwrap();
    let error = select(&report, &empty).unwrap_err().to_string();
    assert!(error.contains("nothing to back up"), "{error}");
}

#[test]
fn blockers_are_explained() {
    let report = report();
    let dir = tempfile::tempdir().unwrap();
    let there = target(dir.path());
    let missing = target(&dir.path().join("missing"));
    let limit = |subject| EstimateBlocker::FsLimit {
        subject,
        bytes: 5 << 30,
        max_bytes: u32::MAX.into(),
    };
    let finding = report.findings[0].id.clone();
    for (blocker, target, expected) in [
        (
            EstimateBlocker::InsufficientSpace {
                required_bytes: 3 << 30,
            },
            &there,
            &["not enough space", "3.00 GiB"][..],
        ),
        (
            limit(FsLimitSubject::File),
            &there,
            &["FAT32", "5.00 GiB", "exFAT or NTFS"],
        ),
        (
            limit(FsLimitSubject::Archive),
            &there,
            &["FAT32", "exFAT or NTFS", "--format dir"],
        ),
        (
            EstimateBlocker::TargetInsideSource { finding },
            &there,
            &["inside", "\"one\""],
        ),
        (EstimateBlocker::EncryptWithDir, &there, &["--format zip"]),
        (EstimateBlocker::NotWritable, &there, &["permissions"]),
        (EstimateBlocker::NotWritable, &missing, &["create it first"]),
    ] {
        let error = BackupError::Blocked {
            blockers: vec![blocker],
        };
        let text = messages::failure(&error, &report, target).to_string();
        for part in expected {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
}

#[test]
fn files_not_saved_are_named_after_a_failed_end() {
    let missing = || {
        let mut value = serde_json::to_value(manifest()).unwrap();
        value["locked"] = serde_json::json!([
            { "source": "{APPDATA}/open.db", "finding_id": report().findings[0].id, "processes": [] }
        ]);
        value["errors"] = serde_json::json!([
            { "source": "{APPDATA}/bad.txt", "code": "io", "message": "boom" }
        ]);
        Box::new(serde_json::from_value(value).unwrap())
    };
    let source = || io::Error::other("boom");
    let not_encrypted = || BackupError::NotEncrypted {
        partial: PathBuf::from("p"),
        manifest: missing(),
        source: source(),
    };
    for error in [
        not_encrypted(),
        BackupError::Rename {
            partial: PathBuf::from("p"),
            unencrypted_copy: None,
            manifest: missing(),
            source: source(),
        },
        BackupError::Cleanup {
            paths: vec![PathBuf::from("a")],
            source: source(),
            cause: Some(Box::new(not_encrypted())),
        },
    ] {
        let text = messages::not_saved_after(&error).join("\n");
        assert!(text.contains("open.db"), "{text}");
        assert!(text.contains("bad.txt"), "{text}");
    }

    // Nothing is missing, or nothing is written: no lines.
    for error in [
        BackupError::NotEncrypted {
            partial: PathBuf::from("p"),
            manifest: Box::new(manifest()),
            source: source(),
        },
        BackupError::Cancelled { partial: None },
    ] {
        assert!(messages::not_saved_after(&error).is_empty());
    }
}

#[test]
fn everything_left_on_the_disk_is_named() {
    let path = |name: &str| PathBuf::from(name);
    let source = || io::Error::other("boom");
    for (error, expected) in [
        (
            BackupError::Cancelled {
                partial: Some(path("p")),
            },
            &["p"][..],
        ),
        (
            BackupError::DiskFull {
                required_bytes: 1,
                partial: Some(path("p")),
                source: source(),
            },
            &["p"],
        ),
        (
            BackupError::NotEncrypted {
                partial: path("p"),
                manifest: Box::new(manifest()),
                source: source(),
            },
            &["the only copy of the backup is NOT ENCRYPTED: p;"],
        ),
        (
            BackupError::Rename {
                partial: path("p"),
                unencrypted_copy: Some(path("plain")),
                manifest: Box::new(manifest()),
                source: source(),
            },
            &[
                "the backup is written: remove `.partial` from the name of p ",
                "plain",
            ],
        ),
        (
            BackupError::Cleanup {
                paths: vec![path("a"), path("b")],
                source: source(),
                cause: Some(Box::new(BackupError::EntryLog { partial: path("c") })),
            },
            &["a", "b", "c"],
        ),
        (BackupError::Cancelled { partial: None }, &[]),
    ] {
        let lines = messages::left_behind(&error);
        assert_eq!(lines.len(), expected.len(), "{lines:?}");
        for (line, part) in lines.iter().zip(expected) {
            assert!(line.contains(part), "{line}");
        }
    }
}

#[tokio::test]
async fn interrupt_cancels_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("to");
    fs::create_dir(&to).unwrap();
    let report = Arc::new(report());
    let selection = select(&report, Path::new("all")).unwrap();
    let interrupt = tokio::time::sleep(std::time::Duration::from_millis(300));
    let force = std::future::pending();
    let status = execute(
        &job(&dir),
        report,
        selection,
        target(&to),
        dir.path(),
        interrupt,
        force,
    )
    .await
    .unwrap();
    assert_eq!(status, Status::Cancelled);
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
}

/// Ctrl+C once the backup has its final name: whether it comes before or after the end, the
/// backup is not reported as cancelled.
#[tokio::test]
async fn late_interrupt_does_not_change_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("to");
    fs::create_dir(&to).unwrap();
    let file = dir.path().join("save.dat");
    fs::write(&file, "save").unwrap();
    let mut finding = finding("save", true);
    finding.target = Target::File {
        path: sk_core::template::PathTemplate::parse(r"{HOME}\save.dat").unwrap(),
        resolved: file,
    };
    finding.id = FindingId::for_target(&finding.target);
    let mut report = report();
    report.findings = vec![finding];
    let report = Arc::new(report);
    let selection = select(&report, Path::new("all")).unwrap();
    let mut env = Environment::fake(&dir.path().join("pc"));
    env.drives.clear();
    let job = BackupJob::new(Arc::new(Config::default()), dir.path().join("data"), env)
        .with_registry(Arc::new(MemRegistry::new()))
        .with_elevation(Arc::new(MockBroker::new()))
        .with_exporters(Arc::new(Endless));
    let output = to.join("backup.zip");
    let interrupt = async {
        while !output.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
    };
    let force = std::future::pending();
    let status = execute(
        &job,
        report,
        selection,
        target(&to),
        dir.path(),
        interrupt,
        force,
    )
    .await
    .unwrap();
    assert_eq!(status, Status::Success);
    assert!(output.is_file());
    assert_eq!(fs::read_dir(&to).unwrap().count(), 1);
}

#[test]
fn answer_to_an_interrupt() {
    assert!(messages::interrupted(false).starts_with("cancelling"));
    assert!(messages::interrupted(true).starts_with("too late to cancel"));
}

/// Does not react to the cancellation, as a read from a network drive that is gone.
struct Hung;

#[async_trait]
impl ExportRunner for Hung {
    async fn run(
        &self,
        _: &str,
        _: &serde_json::Value,
        _: &Path,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        std::thread::sleep(std::time::Duration::from_secs(60));
        Err(ExportError::Cancelled)
    }

    fn elevated_task(&self, _: &str, _: &Path) -> Option<ElevatedTask> {
        None
    }

    async fn elevated_result(
        &self,
        _: &str,
        _: &Path,
        _: ElevatedOutcome,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        unreachable!("no elevated task")
    }
}

#[test]
fn second_interrupt_does_not_wait() {
    use std::time::{Duration, Instant};

    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("to");
    fs::create_dir(&to).unwrap();
    let report = Arc::new(report());
    let selection = select(&report, Path::new("all")).unwrap();
    let job = job(&dir).with_exporters(Arc::new(Hung));
    let started = Instant::now();
    // As `block_on` in `main`.
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let status = runtime.block_on(async {
        let interrupt = tokio::time::sleep(Duration::from_millis(300));
        let force = tokio::time::sleep(Duration::from_millis(600));
        execute(
            &job,
            report,
            selection,
            target(&to),
            dir.path(),
            interrupt,
            force,
        )
        .await
    });
    runtime.shutdown_background();
    assert_eq!(status.unwrap(), Status::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn other_partition_of_the_system_disk_is_described() {
    let warning = |warning| messages::warning(&warning, &report());
    let disk = warning(sk_backup::EstimateWarning::TargetOnSystemDisk);
    assert!(disk.contains("same disk as Windows") && disk.contains("partitions"));
    assert_ne!(
        disk,
        warning(sk_backup::EstimateWarning::TargetOnSystemDrive)
    );
}

#[test]
fn unfinished_backups_are_described() {
    let text = messages::may_remain(Path::new("the-target"), Path::new("the-data"));
    assert!(text.contains("may remain in the-target") && text.contains("may remain in the-data"));

    let warning = |path: &str| {
        let path = PathBuf::from(path);
        let stale = sk_backup::EstimateWarning::StalePartial {
            path: path.clone(),
            modified: None,
            bytes: None,
        };
        (
            messages::warning(&stale, &report()),
            messages::unfinished(&path),
        )
    };
    let (stale, left) = warning("b.zip.partial");
    assert!(stale.contains("not encrypted") && left.contains("NOT encrypted"));
    let (stale, left) = warning("b.zip.age.partial");
    assert!(stale.contains("It is encrypted") && !left.contains("NOT encrypted"));
}
