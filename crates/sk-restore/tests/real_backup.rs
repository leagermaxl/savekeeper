//! Backups written by sk-backup are opened (SPEC-13 T-13-01).

#![allow(clippy::unwrap_used)]

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use sk_backup::{
    run_backup, BackupContext, BackupFormat, BackupOptions, BackupRequest, BackupTarget,
    ExportRunner, RetryPolicy,
};
use sk_core::config::UiLanguage;
use sk_core::env::Environment;
use sk_core::fs::{
    CloudState, DirEntryInfo, EntryKind, EntryMeta, Exclusion, FsError, FsScanner, PathFilter,
    Readability, ReparseKind, WalkControl, WalkOptions, WalkStats,
};
use sk_core::model::{
    Category, EnvironmentSnapshot, Finding, FindingId, LlmMode, ScanOptionsSnapshot, ScanReport,
    Sensitivity, Target,
};
use sk_core::registry::MemRegistry;
use sk_core::template::PathTemplate;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask, MockBroker};
use sk_core::CancellationToken;
use sk_restore::{
    apply, open, plan, ApplySteps, BackupSource, ConflictStrategy, FileAction, JournalAction,
    PlanOptions, PlanStatus, PlanWarning, RestoreContext, RestoreError, RestoreLog, RestoreStatus,
    UnsavedReason,
};
use sk_system::{ExportError, ExportResult, ExportedFile, RestoreHint};
use tempfile::TempDir;
use time::OffsetDateTime;

const PASSPHRASE: &str = "correct horse";

/// Knows only single files and links: the test saves no folders.
struct Files;

impl FsScanner for Files {
    fn metadata(&self, path: &Path) -> Result<EntryMeta, FsError> {
        let meta = fs::symlink_metadata(path)?;
        Ok(EntryMeta {
            kind: if meta.file_type().is_symlink() {
                EntryKind::Reparse(ReparseKind::Junction)
            } else {
                EntryKind::File
            },
            size: meta.len(),
            mtime: meta.modified().ok().map(Into::into),
            ctime: None,
            attrs: 0,
            cloud: CloudState::Local,
        })
    }
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
    fn read_dir(&self, _: &Path) -> Result<Vec<DirEntryInfo>, FsError> {
        Err(FsError::NotFound)
    }
    fn walk(
        &self,
        _: &Path,
        _: &WalkOptions,
        _: &mut dyn FnMut(&DirEntryInfo) -> WalkControl,
        _: &CancellationToken,
    ) -> Result<WalkStats, FsError> {
        Err(FsError::NotFound)
    }
    fn read_head(&self, _: &Path, _: usize) -> Result<Vec<u8>, FsError> {
        Err(FsError::NotFound)
    }
    fn read_small(&self, _: &Path, _: usize) -> Result<Vec<u8>, FsError> {
        Err(FsError::NotFound)
    }
    fn probe_readable(&self, _: &Path) -> Readability {
        Readability::Ok
    }
}

#[derive(Debug)]
struct KeepAll;

impl PathFilter for KeepAll {
    fn check(&self, _: &Path, _: &OsStr, _: bool) -> Exclusion {
        Exclusion::Keep
    }
}

/// `winget.json` without programs.
const LIST: &str = r#"{"Sources":[]}"#;

/// Writes the list of winget, others have nothing; starts no process.
struct FakeExporter;

#[async_trait]
impl ExportRunner for FakeExporter {
    async fn run(
        &self,
        exporter: &str,
        _: &serde_json::Value,
        out_dir: &Path,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        match exporter {
            "winget" => {}
            "wifi" => return Err(ExportError::Timeout),
            _ => return Err(ExportError::NotAvailable),
        }
        fs::write(out_dir.join("winget.json"), LIST)?;
        Ok(ExportResult {
            files: vec![ExportedFile {
                rel_path: "winget.json".into(),
                bytes: LIST.len() as u64,
                blake3: String::new(),
            }],
            warnings: vec![],
            restore_hint: RestoreHint::None,
        })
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
        unreachable!("no elevated exports")
    }
}

fn finding(target: Target) -> Finding {
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::AppData,
        app: None,
        title: "test".to_owned(),
        evidence: vec![],
        stats: None,
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: true,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

fn export(exporter: &str) -> Finding {
    finding(Target::SystemExport {
        exporter_id: exporter.to_owned(),
        params: serde_json::json!({}),
    })
}

/// A folder link that needs no administrator rights.
#[cfg(windows)]
fn link_folder(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j"])
        .args([link, target])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[cfg(not(windows))]
fn link_folder(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

/// Saves `{HOME}\.gitconfig`, a folder that is a link, and one export; two others fail.
async fn make_backup(dir: &Path, format: BackupFormat, passphrase: Option<&str>) -> PathBuf {
    let env = Environment::fake(&dir.join("pc"));
    let template = PathTemplate::parse(r"{HOME}\.gitconfig").unwrap();
    let source = template.resolve(&env, &Default::default()).remove(0);
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, "[user]").unwrap();
    let moved = PathTemplate::parse(r"{HOME}\Moved").unwrap();
    let link = moved.resolve(&env, &Default::default()).remove(0);
    fs::create_dir(dir.join("real")).unwrap();
    link_folder(&link, &dir.join("real"));
    let findings = vec![
        finding(Target::FileSet {
            root: moved,
            resolved: link,
            include: vec![],
            exclude: vec![],
        }),
        finding(Target::File {
            path: template,
            resolved: source,
        }),
        export("winget"),
        export("wifi"),
        export("drivers"),
    ];
    let report = ScanReport {
        schema_version: ScanReport::SCHEMA_VERSION,
        scan_id: uuid::Uuid::new_v4(),
        app_version: "1.0.0".to_owned(),
        started_at: OffsetDateTime::UNIX_EPOCH,
        finished_at: OffsetDateTime::UNIX_EPOCH,
        environment: EnvironmentSnapshot::from_env(&env),
        options: ScanOptionsSnapshot {
            roots: vec![],
            collectors: Default::default(),
            llm: LlmMode::Off,
            max_depth: None,
            drives: None,
            exclude_digest: None,
        },
        findings,
        unknown_summaries: vec![],
        issues: vec![],
        totals: Default::default(),
        owner: None,
    };
    let target = dir.join("target");
    fs::create_dir(&target).unwrap();
    let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let ctx = BackupContext {
        env: Arc::new(env),
        scanner: Arc::new(Files),
        excludes: Arc::new(KeepAll),
        excludes_names_only: Arc::new(KeepAll),
        registry: Arc::new(MemRegistry::new()),
        exporters: Arc::new(FakeExporter),
        elevation: Arc::new(MockBroker::new()),
        data_dir: dir.join("data"),
        app_version: "1.2.3".to_owned(),
        ui_language: UiLanguage::En,
        events,
        cancel: CancellationToken::new(),
    };
    let request = BackupRequest {
        selection: report.findings.iter().map(|f| f.id.clone()).collect(),
        report: Arc::new(report),
        target: BackupTarget {
            parent_dir: target,
            name: "backup".to_owned(),
        },
        options: BackupOptions {
            format,
            compression_level: 6,
            encryption: passphrase.map(Into::into),
            verify: true,
            keep_partial_on_cancel: false,
            retry_locked: RetryPolicy::default(),
        },
    };
    run_backup(request, &ctx).await.unwrap().output_path
}

fn temp() -> TempDir {
    let base = std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"));
    let base = base.unwrap();
    fs::create_dir_all(&base).unwrap();
    let mut builder = tempfile::Builder::new();
    builder.prefix("sk-real-").tempdir_in(base).unwrap()
}

#[tokio::test]
async fn backups_of_every_kind_are_opened() {
    for (format, passphrase) in [
        (BackupFormat::Zip, None),
        (BackupFormat::Dir, None),
        (BackupFormat::Zip, Some(PASSPHRASE)),
    ] {
        let dir = temp();
        let path = make_backup(dir.path(), format, passphrase).await;
        let source = |passphrase: Option<&str>| BackupSource {
            path: path.clone(),
            passphrase: passphrase.map(Into::into),
        };
        if passphrase.is_some() {
            let wrong = open(source(Some("wrong horse")));
            assert!(matches!(wrong, Err(RestoreError::BadPassphrase)));
        }
        let opened = open(source(passphrase)).unwrap();
        let manifest = &opened.manifest;
        assert_eq!(manifest.app_version, "1.2.3");
        let of_kind = |kind| manifest.entries.iter().find(|entry| entry.kind == kind);
        let link = of_kind(sk_backup::EntryKind::Symlink).unwrap();
        assert_eq!(
            link.archive_path,
            format!("files/{}", link.finding_id.as_str())
        );
        let file = of_kind(sk_backup::EntryKind::File).unwrap();
        let files = [
            (file.archive_path.as_str(), "[user]"),
            (manifest.exports[0].files[0].archive_path.as_str(), LIST),
        ];
        for (archive_path, expected) in files {
            let mut content = String::new();
            let read = opened.read_file(archive_path, |file| file.read_to_string(&mut content));
            read.unwrap().unwrap();
            assert_eq!(content, expected);
        }
    }
}

/// On the same computer everything is in its place, on another one nothing is.
#[tokio::test]
async fn a_real_backup_is_planned() {
    let dir = temp();
    let path = make_backup(dir.path(), BackupFormat::Zip, None).await;
    let backup = open(BackupSource {
        path,
        passphrase: None,
    })
    .unwrap();
    let opts = PlanOptions {
        verify_hashes: true,
        ..Default::default()
    };
    for (pc, action) in [
        ("pc", FileAction::SkipIdentical),
        ("other", FileAction::Create),
    ] {
        let mut env = Environment::fake(&dir.path().join(pc));
        env.machine_name = pc.to_owned();
        let plan = plan(&backup, &env, &opts).unwrap();
        assert!(plan.findings.iter().all(|f| f.status == PlanStatus::Ready));
        let unsaved = plan.unsaved.iter();
        let unsaved: Vec<_> = unsaved.map(|e| (&*e.exporter_id, e.reason)).collect();
        let expected = [
            ("wifi", UnsavedReason::Failed),
            ("drivers", UnsavedReason::Unavailable),
        ];
        assert_eq!(unsaved, expected);
        let warning = PlanWarning::DifferentMachine {
            name: "FAKE-PC".to_owned(),
        };
        assert!(plan.warnings.contains(&warning), "{:?}", plan.warnings);
        let actions = plan.totals.actions;
        let (count, other) = match action {
            FileAction::Create => (actions.create, actions.identical),
            _ => (actions.identical, actions.create),
        };
        assert_eq!((count.files, count.bytes), (1, 6));
        assert_eq!((other.files, actions.links), (0, 1));
        assert!(!dir.path().join("other").exists());
    }
}

/// Backups of every kind are restored for another user: to an empty profile, once more, and
/// over a file that is there.
#[tokio::test]
async fn a_real_backup_is_restored() {
    for (format, passphrase) in [
        (BackupFormat::Zip, None),
        (BackupFormat::Dir, None),
        (BackupFormat::Zip, Some(PASSPHRASE)),
    ] {
        let dir = temp();
        let path = make_backup(dir.path(), format, passphrase).await;
        let source = |env: &Environment| {
            let template = PathTemplate::parse(r"{HOME}\.gitconfig").unwrap();
            template.resolve(env, &Default::default()).remove(0)
        };
        let saved = source(&Environment::fake(&dir.path().join("pc")));
        let backup = open(BackupSource {
            path,
            passphrase: passphrase.map(Into::into),
        })
        .unwrap();
        let env = Environment::fake(&dir.path().join("other"));
        let target = source(&env);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        let data_dir = dir.path().join("data");
        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let ctx = RestoreContext {
            env: &env,
            data_dir: &data_dir,
            elevation: &MockBroker::new(),
            retry_locked: RetryPolicy::default(),
            events,
            cancel: CancellationToken::new(),
        };
        let steps = ApplySteps {
            files: true,
            ..Default::default()
        };
        let opts = PlanOptions {
            default_strategy: ConflictStrategy::Overwrite,
            ..Default::default()
        };
        for (existing, expected) in [
            (None, (1, 0, 0)),
            (Some("[user]"), (0, 0, 1)),
            (Some("[mine]"), (0, 1, 0)),
        ] {
            if let Some(existing) = existing {
                fs::write(&target, existing).unwrap();
            }
            let plan = plan(&backup, &env, &opts).unwrap();
            let report = apply(&backup, &plan, steps, &ctx).await.unwrap();
            assert_eq!(report.status, RestoreStatus::Finished);
            let files = report.files;
            let counts = (files.created, files.overwritten, files.identical);
            assert_eq!((counts, files.failed, files.links), (expected, 0, 1));
            assert_eq!(fs::read_to_string(&target).unwrap(), "[user]");
            if existing != Some("[user]") {
                let time = |path| fs::metadata(path).unwrap().modified().unwrap();
                assert_eq!(time(&target), time(&saved));
            }
            let log = RestoreLog::read(&data_dir, report.restore_id).unwrap();
            assert_eq!(log.report, report);
            let mut replaced = log.records.iter();
            let replaced = replaced.find(|r| r.action == JournalAction::Overwrite);
            assert_eq!(replaced.is_some(), files.overwritten == 1);
            if let Some(copy) = replaced.and_then(|record| record.backup_copy.as_ref()) {
                assert!(copy.starts_with(target.parent().unwrap()));
                assert_eq!(fs::read_to_string(copy).unwrap(), "[mine]");
            }
        }
    }
}
