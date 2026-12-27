//! A backup of the profile `gamer` is restored for another user and rolled back (SPEC-13 §6,
//! T-13-05).

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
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
use sk_core::env::{Environment, KnownFolder};
use sk_core::fs::{Exclusion, PathFilter};
use sk_core::model::{
    Category, EnvironmentSnapshot, Finding, FindingId, LlmMode, ScanOptionsSnapshot, ScanReport,
    Sensitivity, Target,
};
use sk_core::registry::MemRegistry;
use sk_core::template::PathTemplate;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask, MockBroker};
use sk_core::CancellationToken;
use sk_restore::{
    apply, open, plan, rollback_files, ApplySteps, BackupSource, ConflictStrategy, OpenedBackup,
    PlanOptions, RestoreContext, RestoreLog, RestoreReport, RollbackReport, RollbackStatus,
};
use sk_scan::RealFs;
use sk_system::{ExportError, ExportResult};
use sk_testkit::{materialize_profile, tree_hash};
use tempfile::TempDir;
use time::OffsetDateTime;

/// Folders of `gamer` without its large files: 6 MiB, with a read-only file.
const FOLDERS: [&str; 3] = [
    r"{LOCALLOW}\Team Cherry\Hollow Knight",
    r"{DOCUMENTS}\My Games\Skyrim Special Edition",
    r"{APPDATA}\obs-studio",
];
/// Hidden, of the system.
const FILE: &str = r"{DESKTOP}\desktop.ini";

#[derive(Debug)]
struct KeepAll;

impl PathFilter for KeepAll {
    fn check(&self, _: &Path, _: &OsStr, _: bool) -> Exclusion {
        Exclusion::Keep
    }
}

struct NoExports;

#[async_trait]
impl ExportRunner for NoExports {
    async fn run(
        &self,
        _: &str,
        _: &serde_json::Value,
        _: &Path,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        unreachable!("no exports")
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
        unreachable!("no exports")
    }
}

fn resolve(env: &Environment, template: &str) -> PathBuf {
    let template = PathTemplate::parse(template).unwrap();
    template.resolve(env, &Default::default()).remove(0)
}

fn findings(env: &Environment) -> Vec<Finding> {
    let folders = FOLDERS.map(|root| Target::FileSet {
        root: PathTemplate::parse(root).unwrap(),
        resolved: resolve(env, root),
        include: vec![],
        exclude: vec![],
    });
    let file = Target::File {
        path: PathTemplate::parse(FILE).unwrap(),
        resolved: resolve(env, FILE),
    };
    let targets = folders.into_iter().chain([file]);
    let finding = |target| Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::GameSave,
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
    };
    targets.map(finding).collect()
}

async fn back_up(dir: &Path, env: Environment) -> OpenedBackup {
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
        findings: findings(&env),
        unknown_summaries: vec![],
        issues: vec![],
        totals: Default::default(),
        owner: None,
    };
    let target = dir.join("target");
    fs::create_dir(&target).unwrap();
    let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let ctx = BackupContext {
        scanner: Arc::new(RealFs::new(&env)),
        env: Arc::new(env),
        excludes: Arc::new(KeepAll),
        excludes_names_only: Arc::new(KeepAll),
        registry: Arc::new(MemRegistry::new()),
        exporters: Arc::new(NoExports),
        elevation: Arc::new(MockBroker::new()),
        data_dir: dir.join("backup-data"),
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
            format: BackupFormat::Zip,
            compression_level: 1,
            encryption: None,
            verify: false,
            keep_partial_on_cancel: false,
            retry_locked: RetryPolicy::default(),
        },
    };
    let path = run_backup(request, &ctx).await.unwrap().output_path;
    open(BackupSource {
        path,
        passphrase: None,
    })
    .unwrap()
}

fn temp() -> TempDir {
    let base = std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"));
    let base = base.unwrap();
    fs::create_dir_all(&base).unwrap();
    let mut builder = tempfile::Builder::new();
    builder.prefix("sk-rollback-").tempdir_in(base).unwrap()
}

/// Another computer with its data folder.
struct Other {
    root: PathBuf,
    env: Environment,
    data_dir: PathBuf,
}

impl Other {
    async fn restore(&self, backup: &OpenedBackup, strategy: ConflictStrategy) -> RestoreReport {
        let opts = PlanOptions {
            default_strategy: strategy,
            ..Default::default()
        };
        let plan = plan(backup, &self.env, &opts).unwrap();
        let steps = ApplySteps {
            files: true,
            ..Default::default()
        };
        let report = apply(backup, &plan, steps, &self.ctx()).await.unwrap();
        assert_eq!(report.files.failed, 0, "{:?}", report.errors);
        assert_eq!(report.files.without_metadata, 0);
        report
    }

    async fn roll_back(&self, report: &RestoreReport) -> RollbackReport {
        let log = RestoreLog::read(&self.data_dir, report.restore_id).unwrap();
        let result = rollback_files(&log, &self.ctx()).await.unwrap();
        assert_eq!(result.status, RollbackStatus::Finished, "{result:?}");
        result
    }

    fn ctx(&self) -> RestoreContext<'_> {
        static BROKER: std::sync::LazyLock<MockBroker> = std::sync::LazyLock::new(MockBroker::new);
        RestoreContext {
            env: &self.env,
            data_dir: &self.data_dir,
            elevation: &*BROKER,
            retry_locked: RetryPolicy::default(),
            events: tokio::sync::mpsc::unbounded_channel().0,
            cancel: CancellationToken::new(),
        }
    }

    /// Paths, attributes, times and contents of all files; old files are not shown.
    fn state(&self) -> BTreeMap<String, String> {
        let mut files = tree_hash(&self.root);
        files.retain(|path, _| !path.contains(".savekeeper-restore-backup"));
        for (path, state) in &mut files {
            let meta = fs::metadata(self.root.join(path)).unwrap();
            let times = (meta.modified().unwrap(), meta.created().ok());
            *state += &format!(" {:x} {times:?}", attributes(&meta));
        }
        files
    }
}

/// Read-only, hidden, system, archive: a backup has no others (SPEC-10 §4.4). In `target` new
/// files also get "not content indexed" from the folder.
const SAVED: u32 = 0x27;

#[cfg(windows)]
fn attributes(meta: &fs::Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(meta)
}

#[cfg(not(windows))]
fn attributes(_: &fs::Metadata) -> u32 {
    0
}

fn set_read_only(path: &Path, is_read_only: bool) {
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(is_read_only);
    fs::set_permissions(path, permissions).unwrap();
}

#[tokio::test]
async fn gamer_is_restored_and_rolled_back() {
    let dir = temp();
    let pc = materialize_profile("gamer", &dir.path().join("pc")).unwrap();
    let source = pc.clone();
    let backup = back_up(dir.path(), pc).await;
    let root = dir.path().join("other");
    let mut env = Environment::fake(&root);
    env.user_name = "somebody".to_owned();
    fs::create_dir_all(env.known_folder(KnownFolder::Home).unwrap()).unwrap();
    let other = Other {
        root,
        env,
        data_dir: dir.path().join("data"),
    };

    // Everything is there, with times and attributes.
    let first = other.restore(&backup, ConflictStrategy::Skip).await;
    let created = first.files.created;
    assert!(created > 15, "{:?}", first.files);
    for folder in FOLDERS {
        let (saved, restored) = (resolve(&source, folder), resolve(&other.env, folder));
        assert_eq!(tree_hash(&restored), tree_hash(&saved), "{folder}");
    }
    let prefs = r"{DOCUMENTS}\My Games\Skyrim Special Edition\SkyrimPrefs.ini";
    for file in [FILE, prefs] {
        let look = |env| {
            let meta = fs::metadata(resolve(env, file)).unwrap();
            (meta.modified().unwrap(), attributes(&meta) & SAVED)
        };
        assert_eq!(look(&other.env), look(&source), "{file}");
    }

    // Once more: nothing to do, and nothing to undo.
    let before = other.state();
    let again = other.restore(&backup, ConflictStrategy::Overwrite).await;
    assert_eq!(again.files.identical, created);
    let result = other.roll_back(&again).await;
    assert_eq!((result.restored, result.deleted), (0, 0));
    assert_eq!(other.state(), before);

    // The user goes on playing: changes files, one gets another name, one is deleted.
    let knight = resolve(&other.env, FOLDERS[0]);
    fs::write(knight.join("user1.dat"), "a newer save").unwrap();
    let old = dir.path().join("aside");
    fs::rename(knight.join("shared.dat"), &old).unwrap();
    fs::write(knight.join("SHARED.dat"), "in capitals").unwrap();
    fs::rename(knight.join("output_log.txt"), dir.path().join("log")).unwrap();
    let prefs = resolve(&other.env, prefs);
    set_read_only(&prefs, false);
    fs::write(&prefs, "[Display]").unwrap();
    set_read_only(&prefs, true);
    let before = other.state();
    let names = |state: &BTreeMap<String, String>| state.keys().cloned().collect::<Vec<_>>();
    assert!(names(&before)
        .iter()
        .any(|name| name.ends_with("SHARED.dat")));

    let second = other.restore(&backup, ConflictStrategy::Overwrite).await;
    // Without regard to case the names are the same only on Windows.
    let (overwritten, new) = if cfg!(windows) { (3, 1) } else { (2, 2) };
    assert_eq!(second.files.overwritten, overwritten);
    assert_eq!(second.files.created, new);
    assert_eq!(tree_hash(&knight).len(), if cfg!(windows) { 4 } else { 5 });
    assert_ne!(other.state(), before);
    let result = other.roll_back(&second).await;
    assert_eq!((result.restored, result.deleted), (overwritten, new));
    assert_eq!(result.kept_changed, [] as [PathBuf; 0]);
    assert_eq!(other.state(), before);

    // The first restore too: only what the user has changed stays.
    let result = other.roll_back(&first).await;
    // One is deleted already, and on Windows three are changed.
    assert_eq!(result.kept_changed.len() as u64, overwritten);
    let left = other.state();
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(left.iter().all(|(path, state)| before[path] == *state));
    assert!(!resolve(&other.env, FOLDERS[2]).exists());
    // For the removal of the test folder.
    set_read_only(&prefs, false);
}
