//! Registry keys are saved, restored and rolled back with the real `reg.exe` (SPEC-13 §6,
//! T-13-06). Everything happens in temporary keys below `HKCU\Software\SaveKeeperTest`.

#![cfg(windows)]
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
use sk_core::fs::{Exclusion, PathFilter};
use sk_core::model::{
    Category, EnvironmentSnapshot, Finding, FindingId, LlmMode, RegHive, ScanOptionsSnapshot,
    ScanReport, Sensitivity, Target,
};
use sk_core::registry::{KeyState, RegValue, RegistryReader, SystemRegistry};
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask, MockBroker};
use sk_core::CancellationToken;
use sk_restore::{
    apply, open, plan, rollback_registry, ApplySteps, BackupSource, OpenedBackup, PlanStatus,
    RegistryRollbackReport, RestoreContext, RestoreErrorCode, RestoreLog, RestoreReport,
    RollbackStatus,
};
use sk_scan::RealFs;
use sk_system::{ExportError, ExportResult};
use sk_testkit::RegTestKey;
use tempfile::TempDir;
use time::OffsetDateTime;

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

struct Pc {
    dir: TempDir,
    data_dir: PathBuf,
    env: Environment,
}

impl Pc {
    fn new() -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        let base = std::path::absolute(base).unwrap();
        fs::create_dir_all(&base).unwrap();
        let mut builder = tempfile::Builder::new();
        let dir = builder.prefix("sk-registry-").tempdir_in(base).unwrap();
        let env = Environment::fake(&dir.path().join("pc"));
        let data_dir = dir.path().join("Папка с данными 🎮 & %TEMP%");
        Self { dir, data_dir, env }
    }

    async fn back_up(&self, key: &str, recursive: bool) -> OpenedBackup {
        let target = Target::Registry {
            hive: RegHive::Hkcu,
            key: key.to_owned(),
            recursive,
        };
        let finding = Finding {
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
        let report = ScanReport {
            schema_version: ScanReport::SCHEMA_VERSION,
            scan_id: uuid::Uuid::new_v4(),
            app_version: "1.0.0".to_owned(),
            started_at: OffsetDateTime::UNIX_EPOCH,
            finished_at: OffsetDateTime::UNIX_EPOCH,
            environment: EnvironmentSnapshot::from_env(&self.env),
            options: ScanOptionsSnapshot {
                roots: vec![],
                collectors: Default::default(),
                llm: LlmMode::Off,
                max_depth: None,
                drives: None,
                exclude_digest: None,
            },
            findings: vec![finding],
            unknown_summaries: vec![],
            issues: vec![],
            totals: Default::default(),
            owner: None,
        };
        let parent_dir = self.dir.path().join("target");
        fs::create_dir(&parent_dir).unwrap();
        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let ctx = BackupContext {
            scanner: Arc::new(RealFs::new(&self.env)),
            env: Arc::new(self.env.clone()),
            excludes: Arc::new(KeepAll),
            excludes_names_only: Arc::new(KeepAll),
            registry: Arc::new(SystemRegistry),
            exporters: Arc::new(NoExports),
            elevation: Arc::new(MockBroker::new()),
            data_dir: self.dir.path().join("backup-data"),
            app_version: "1.2.3".to_owned(),
            ui_language: UiLanguage::En,
            events,
            cancel: CancellationToken::new(),
        };
        let request = BackupRequest {
            selection: report.findings.iter().map(|f| f.id.clone()).collect(),
            report: Arc::new(report),
            target: BackupTarget {
                parent_dir,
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
        let passphrase = None;
        open(BackupSource { path, passphrase }).unwrap()
    }

    /// Restores the registry with the public functions.
    async fn restore(&self, backup: &OpenedBackup) -> RestoreReport {
        let plan = plan(backup, &self.env, &Default::default()).unwrap();
        assert_eq!(plan.findings[0].status, PlanStatus::Ready);
        assert!(plan.findings[0].registry.as_ref().unwrap().exists);
        let steps = ApplySteps {
            registry: true,
            ..Default::default()
        };
        let data_dir = &self.data_dir;
        let elevation = MockBroker::new();
        let ctx = context(&self.env, data_dir, &elevation);
        let report = apply(backup, &plan, steps, &ctx).await.unwrap();
        report
    }

    async fn undo(&self, report: &RestoreReport) -> RegistryRollbackReport {
        let data_dir = &self.data_dir;
        let log = RestoreLog::read(data_dir, report.restore_id).unwrap();
        let elevation = MockBroker::new();
        let ctx = context(&self.env, data_dir, &elevation);
        let result = rollback_registry(&log, &ctx).await.unwrap();
        assert_eq!(result.errors, []);
        assert_eq!(result.status, RollbackStatus::Finished);
        result
    }
}

fn context<'a>(
    env: &'a Environment,
    data_dir: &'a Path,
    elevation: &'a MockBroker,
) -> RestoreContext<'a> {
    let (events, _) = tokio::sync::mpsc::unbounded_channel();
    RestoreContext {
        env,
        data_dir,
        elevation,
        retry_locked: RetryPolicy::default(),
        events,
        cancel: CancellationToken::new(),
    }
}

fn utf16z(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().chain([0]);
    units.flat_map(u16::to_le_bytes).collect()
}

/// Values of all types and names that need care.
fn fill(key: &RegTestKey) {
    key.set_raw_value("", 1, &utf16z(r#"default "quoted" C:\path\"#));
    let lines = "one\r\ntwo\n[HKEY_CURRENT_USER\\Software\\SaveKeeperTest\\never]\r\n\"x\"=-";
    key.set_raw_value("lines", 1, &utf16z(lines));
    key.set_raw_value("Привет ✓ 🎮", 1, &utf16z("мир 🎮\t;"));
    key.set_raw_value(r#"na"me\=;[x] "#, 1, &utf16z(""));
    key.set_raw_value("expand", 2, &utf16z(r"%USERPROFILE%\x"));
    let long: Vec<u8> = (0..100_000u32).map(|n| (n % 251) as u8).collect();
    key.set_raw_value("long binary", 3, &long);
    key.set_raw_value("empty binary", 3, &[]);
    key.set_raw_value("dword", 4, &7u32.to_le_bytes());
    key.set_raw_value("short dword", 4, &[1, 2, 3]);
    key.set_raw_value("big endian", 5, &[0, 0, 0, 5]);
    let multi = [utf16z("first"), utf16z("second"), vec![0, 0]].concat();
    key.set_raw_value("multi", 7, &multi);
    key.set_raw_value("none", 0, &[1, 2, 3]);
    key.set_raw_value("resource", 8, &[9; 40]);
    key.set_raw_value("qword", 11, &8u64.to_le_bytes());
    for name in ["Empty", "a]b", " [x; y ", r"Подключ\Deep"] {
        key.key().create_subkey(name).unwrap();
    }
    let (sub, _) = key.key().create_subkey(r"Подключ\Deep").unwrap();
    sub.set_value("n", &42u32).unwrap();
}

/// All keys and values of the key, sorted.
fn tree(key: &str) -> Vec<(String, Vec<RegValue>)> {
    let mut out = Vec::new();
    let mut stack = vec![key.to_owned()];
    while let Some(path) = stack.pop() {
        let mut values = SystemRegistry.values(RegHive::Hkcu, &path).unwrap();
        values.sort_by(|a, b| a.name.cmp(&b.name));
        let names = SystemRegistry.subkeys(RegHive::Hkcu, &path);
        stack.extend(names.iter().map(|name| format!(r"{path}\{name}")));
        out.push((path, values));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Removes everything in the temporary key.
fn empty(key: &RegTestKey) {
    let names: Vec<String> = key.key().enum_keys().map(Result::unwrap).collect();
    for name in names {
        key.key().delete_subkey_all(name).unwrap();
    }
    let names: Vec<String> = key.key().enum_values().map(|v| v.unwrap().0).collect();
    for name in names {
        key.key().delete_value(name).unwrap();
    }
}

#[tokio::test]
async fn a_key_returns_as_it_was() {
    let pc = Pc::new();
    let key = RegTestKey::new();
    fill(&key);
    let saved = tree(key.subkey());
    // The scanner may know the key in another case.
    let backup = pc.back_up(&key.subkey().to_uppercase(), true).await;
    // Nothing is changed, so nothing is imported.
    let report = pc.restore(&backup).await;
    assert_eq!(
        (report.registry.imported, report.registry.identical),
        (0, 1)
    );

    empty(&key);
    key.set_raw_value("dword", 1, &utf16z("another type"));
    key.set_raw_value("lines", 1, &utf16z("old\r\nlines"));
    key.set_raw_value("mine", 1, &utf16z("stays"));
    let before = tree(key.subkey());
    let report = pc.restore(&backup).await;
    assert_eq!(
        (report.errors.as_slice(), report.registry.imported),
        (&[][..], 1)
    );
    let mut restored = tree(key.subkey());
    let root = &mut restored[0].1;
    root.retain(|value| value.name != "mine");
    assert_eq!(restored, saved);
    let never = r"Software\SaveKeeperTest\never";
    assert_eq!(
        SystemRegistry.key_state(RegHive::Hkcu, never),
        KeyState::Missing
    );

    // The user has changed one of them since.
    key.set_raw_value("dword", 4, &8u32.to_le_bytes());
    let result = pc.undo(&report).await;
    assert!(result.has_new);
    assert_eq!(result.kept_changed.len(), 1);
    let now = tree(key.subkey());
    let get = |tree: &[(String, Vec<RegValue>)], name: &str| {
        let value = tree[0].1.iter().find(|value| value.name == name);
        value.unwrap().data.clone()
    };
    for name in ["lines", "mine"] {
        assert_eq!(get(&now, name), get(&before, name));
    }
    assert_eq!(get(&now, "dword"), sk_core::registry::RegData::Dword(8));
    // What was new stays.
    assert_eq!(get(&now, "long binary"), get(&saved, "long binary"));
}

/// `reg.exe export` would leave out such a value and those after it.
#[tokio::test]
async fn long_names_hide_nothing() {
    let long = "0".repeat(300);
    let pc = Pc::new();
    let key = RegTestKey::new();
    key.set_raw_value("a", 1, &utf16z("saved"));
    let backup = pc.back_up(key.subkey(), true).await;
    let set = |value: &str| key.set_raw_value("a", 1, &utf16z(value));
    let get = || key.key().get_value::<String, _>("a").unwrap();

    // It was there before the restore.
    empty(&key);
    key.set_raw_value(&long, 1, &utf16z("x"));
    set("mine");
    let report = pc.restore(&backup).await;
    assert_eq!((report.registry.imported, get().as_str()), (1, "saved"));
    let result = pc.undo(&report).await;
    assert_eq!((result.restored, result.has_new), (1, false));
    assert_eq!(get(), "mine");

    // It has appeared since.
    empty(&key);
    set("old");
    let report = pc.restore(&backup).await;
    key.set_raw_value(&long, 1, &utf16z("x"));
    set("changed");
    let result = pc.undo(&report).await;
    assert_eq!((result.restored, result.kept_changed.len()), (0, 1));
    assert_eq!(get(), "changed");
}

/// The longest name of a subkey, which an export would leave out with those after it, and `/`,
/// which does not separate keys.
#[tokio::test]
async fn subkeys_with_unusual_names_return() {
    let pc = Pc::new();
    let key = RegTestKey::new();
    let sub = |name: &str| key.key().create_subkey(name).unwrap().0;
    for name in ["a/b", "zz"] {
        sub(name).set_value("v", &"saved").unwrap();
    }
    let backup = pc.back_up(key.subkey(), true).await;
    let report = pc.restore(&backup).await;
    assert_eq!((report.registry.identical, report.errors.len()), (1, 0));
    sub(&"n".repeat(255)).set_value("v", &"x").unwrap();
    for name in ["a/b", "zz"] {
        sub(name).set_value("v", &"mine").unwrap();
    }
    let report = pc.restore(&backup).await;
    assert_eq!((report.registry.imported, report.errors.len()), (1, 0));
    let get = |name: &str| sub(name).get_value::<String, _>("v").unwrap();
    assert_eq!([get("a/b"), get("zz")], ["saved", "saved"]);
    let result = pc.undo(&report).await;
    assert_eq!((result.restored, result.has_new), (1, false));
    assert_eq!([get("a/b"), get("zz")], ["mine", "mine"]);
}

/// `reg.exe` cannot open such a file.
#[tokio::test]
async fn a_long_data_folder_changes_nothing() {
    let mut pc = Pc::new();
    let key = RegTestKey::new();
    key.set_raw_value("a", 1, &utf16z("saved"));
    let backup = pc.back_up(key.subkey(), true).await;
    key.set_raw_value("a", 1, &utf16z("mine"));
    let before = tree(key.subkey());
    pc.data_dir.extend(["x".repeat(100), "y".repeat(100)]);
    let report = pc.restore(&backup).await;
    assert_eq!(report.registry.failed, 1);
    assert_eq!(report.errors[0].code, RestoreErrorCode::InvalidPath);
    assert_eq!(tree(key.subkey()), before);
}

#[tokio::test]
async fn a_key_without_its_subkeys_returns_alone() {
    let pc = Pc::new();
    let key = RegTestKey::new();
    let (sub, _) = key.key().create_subkey("sub").unwrap();
    key.set_raw_value("a", 1, &utf16z("saved"));
    sub.set_value("b", &"saved").unwrap();
    let backup = pc.back_up(key.subkey(), false).await;
    key.set_raw_value("a", 1, &utf16z("mine"));
    sub.set_value("b", &"mine").unwrap();
    let before = tree(key.subkey());
    let report = pc.restore(&backup).await;
    assert_eq!(
        (report.errors.as_slice(), report.registry.imported),
        (&[][..], 1)
    );
    let now = tree(key.subkey());
    assert_ne!(now[0], before[0]);
    assert_eq!(now[1], before[1]);
    let result = pc.undo(&report).await;
    assert_eq!((result.restored, result.has_new), (1, false));
    assert_eq!(tree(key.subkey()), before);

    // What the parser refuses in a subkey is no matter of this finding.
    let report = pc.restore(&backup).await;
    sub.create_subkey("line\r\nbreak").unwrap();
    let result = pc.undo(&report).await;
    assert_eq!((result.restored, result.has_new), (1, false));
    assert_eq!(tree(key.subkey())[0], before[0]);
}
