//! A fake machine with something of every kind to save, and its backups; starts no process.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::{fs, io::Read};

use async_trait::async_trait;
use sk_core::config::UiLanguage;
use sk_core::events::Event;
use sk_core::model::{
    EnvironmentSnapshot, Finding, FindingId, LlmMode, RegHive, ScanOptionsSnapshot, ScanReport,
};
use sk_core::path::to_extended;
use sk_core::registry::{MemRegistry, RegData};
use sk_core::template::PathTemplate;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask, MockBroker};
use sk_core::CancellationToken;
use sk_system::{ExportError, ExportResult, ExportedFile, RestoreHint};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::*;
use crate::files::test_fs::{finding, DiskFs, TestExcludes};
use crate::sink::SinkEntry;
use crate::{BackupManifest, BackupOptions, BackupTarget, ExportRunner, RetryPolicy};

#[path = "../../tests/common/schema_check.rs"]
mod schema_check;

pub(super) const FORMATS: [BackupFormat; 2] = [BackupFormat::Zip, BackupFormat::Dir];

/// What the fake export writes; stands for a Wi-Fi key.
pub(super) const SECRET: &str = "keyMaterial-hunter2";

type OnExport = dyn Fn(&Path) -> Result<(), ExportError> + Send + Sync;
type OnFile = dyn Fn(&str) -> Result<(), SinkError> + Send + Sync;

/// Exporter that writes one file with [`SECRET`] and then calls `after`.
pub(super) struct FakeExporter {
    after: Box<OnExport>,
    /// Folders it wrote into.
    pub folders: Mutex<Vec<PathBuf>>,
}

#[async_trait]
impl ExportRunner for FakeExporter {
    async fn run(
        &self,
        _: &str,
        _: &serde_json::Value,
        out_dir: &Path,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        self.folders.lock().unwrap().push(out_dir.to_owned());
        fs::write(out_dir.join("Wi-Fi.xml"), SECRET).unwrap();
        tokio::task::yield_now().await;
        (self.after)(out_dir)?;
        Ok(ExportResult {
            files: vec![ExportedFile {
                rel_path: "Wi-Fi.xml".into(),
                bytes: 0,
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

/// Stands for `reg.exe`.
struct FakeBranches;

#[async_trait]
impl BranchExporter for FakeBranches {
    async fn export(
        &self,
        _: RegHive,
        _: &str,
        out_file: &Path,
        _: &CancellationToken,
    ) -> Result<bool, ExportError> {
        fs::write(out_file, "exported branch")?;
        Ok(true)
    }
}

/// What the hook gets once the container is complete and closed.
pub(super) const CLOSED: &str = "<closed>";

/// What the hook gets every time the container is finished, but not closed.
pub(super) const SEALED: &str = "<sealed>";

/// Calls a hook before every file of the container and after its end.
struct HookSink {
    inner: Box<dyn ArchiveSink>,
    hook: Arc<OnFile>,
}

impl ArchiveSink for HookSink {
    fn add_file(
        &mut self,
        entry: &SinkEntry<'_>,
        content: &mut dyn Read,
        cancel: &CancellationToken,
    ) -> Result<u64, SinkError> {
        (self.hook)(entry.archive_path)?;
        self.inner.add_file(entry, content, cancel)
    }
    fn add_dir(&mut self, entry: &SinkEntry<'_>) -> Result<(), SinkError> {
        self.inner.add_dir(entry)
    }
    fn size(&self) -> u64 {
        self.inner.size()
    }
    fn seal(&mut self) -> Result<u64, SinkError> {
        let size = self.inner.seal()?;
        (self.hook)(SEALED)?;
        Ok(size)
    }
    fn reopen(&mut self) -> Result<(), SinkError> {
        self.inner.reopen()
    }
    fn retract(&mut self, archive_path: &str) -> Result<(), SinkError> {
        self.inner.retract(archive_path)
    }
    fn layout(&self) -> Option<crate::sink::Layout> {
        self.inner.layout()
    }
    fn finish(self: Box<Self>) -> Result<u64, SinkError> {
        let size = self.inner.finish()?;
        (self.hook)(CLOSED)?;
        Ok(size)
    }
}

/// Folders of a test under `<workspace>/target/tmp`, removed on drop.
pub(super) struct World {
    dir: TempDir,
    pub ctx: BackupContext,
    pub events: UnboundedReceiver<Event>,
    pub exporter: Arc<FakeExporter>,
    pub findings: Vec<Finding>,
    pub options: BackupOptions,
    pub hook: Arc<OnFile>,
}

impl World {
    /// Files, a single file, two registry keys and a system export.
    pub fn new(format: BackupFormat) -> Self {
        let mut world = Self::empty(format);
        world.write(r"{APPDATA}\Game\a.sav", "first save");
        world.write(r"{APPDATA}\Game\slot 2\b.sav", "second save");
        let hidden = world.write(r"{APPDATA}\Game\readonly.cfg", "x=1");
        sk_core::fs::set_attributes(&hidden, 0x1).unwrap();
        fs::create_dir(world.path(r"{APPDATA}\Game").join("empty")).unwrap();
        world.write(r"{HOME}\.gitconfig", "[user]");
        world.write(r"{HOME}\not selected.txt", "no");
        let registry = |key: &str, recursive| Target::Registry {
            hive: RegHive::Hkcu,
            key: key.to_owned(),
            recursive,
        };
        world.findings = vec![
            world.set(r"{APPDATA}\Game"),
            finding(Target::File {
                path: PathTemplate::parse(r"{HOME}\.gitconfig").unwrap(),
                resolved: world.path(r"{HOME}\.gitconfig"),
            }),
            finding(registry(r"Software\Tree", true)),
            finding(registry(r"Software\Flat", false)),
            finding(Target::SystemExport {
                exporter_id: "wifi".to_owned(),
                params: serde_json::json!({ "entries": [] }),
            }),
        ];
        world
    }

    /// Without findings.
    pub fn empty(format: BackupFormat) -> Self {
        let base =
            std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"))
                .unwrap();
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("sk-bs-")
            .tempdir_in(&base)
            .unwrap();
        fs::create_dir(dir.path().join("target")).unwrap();
        let mut registry = MemRegistry::new();
        registry.add_key(RegHive::Hkcu, r"Software\Tree");
        registry.set_value(
            RegHive::Hkcu,
            r"Software\Flat",
            "v",
            RegData::String("1".to_owned()),
        );
        let (tx, events) = unbounded_channel();
        let exporter = Arc::new(FakeExporter {
            after: Box::new(|_| Ok(())),
            folders: Mutex::default(),
        });
        Self {
            ctx: BackupContext {
                env: Arc::new(Environment::fake(&dir.path().join("pc"))),
                scanner: Arc::new(DiskFs::default()),
                excludes: Arc::new(TestExcludes::default()),
                excludes_names_only: Arc::new(TestExcludes::default()),
                registry: Arc::new(registry),
                exporters: exporter.clone(),
                elevation: Arc::new(MockBroker::new()),
                data_dir: dir.path().join("data"),
                app_version: "1.2.3".to_owned(),
                ui_language: UiLanguage::Auto,
                events: tx,
                cancel: CancellationToken::new(),
            },
            dir,
            events,
            exporter,
            findings: vec![],
            options: BackupOptions {
                format,
                compression_level: 6,
                encryption: None,
                verify: true,
                keep_partial_on_cancel: false,
                retry_locked: RetryPolicy {
                    attempts: 1,
                    delays_ms: vec![1],
                },
            },
            hook: Arc::new(|_| Ok(())),
        }
    }

    pub fn keep_partial(mut self, keep: bool) -> Self {
        self.options.keep_partial_on_cancel = keep;
        self
    }

    /// Lets the exporter do something after it has written its file.
    pub fn after_export(
        &mut self,
        after: impl Fn(&Path) -> Result<(), ExportError> + Send + Sync + 'static,
    ) {
        self.exporter = Arc::new(FakeExporter {
            after: Box::new(after),
            folders: Mutex::default(),
        });
        self.ctx.exporters = self.exporter.clone();
    }

    pub fn on_file(
        &mut self,
        hook: impl Fn(&str) -> Result<(), SinkError> + Send + Sync + 'static,
    ) {
        self.hook = Arc::new(hook);
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }

    pub fn target(&self) -> PathBuf {
        self.root().join("target")
    }

    pub fn path(&self, template: &str) -> PathBuf {
        PathTemplate::parse(template)
            .unwrap()
            .resolve(&self.ctx.env, &Default::default())
            .remove(0)
    }

    pub fn write(&self, template: &str, content: &str) -> PathBuf {
        let path = self.path(template);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub fn set(&self, root: &str) -> Finding {
        finding(Target::FileSet {
            root: PathTemplate::parse(root).unwrap(),
            resolved: self.path(root),
            include: vec![],
            exclude: vec![],
        })
    }

    pub fn request(&self) -> BackupRequest {
        let selection: BTreeSet<FindingId> = self.findings.iter().map(|f| f.id.clone()).collect();
        // One more in the report that is not selected.
        let mut findings = self.findings.clone();
        findings.push(finding(Target::File {
            path: PathTemplate::parse(r"{HOME}\not selected.txt").unwrap(),
            resolved: self.path(r"{HOME}\not selected.txt"),
        }));
        BackupRequest {
            report: Arc::new(ScanReport {
                schema_version: ScanReport::SCHEMA_VERSION,
                scan_id: Uuid::new_v4(),
                app_version: "1.0.0".to_owned(),
                started_at: OffsetDateTime::UNIX_EPOCH,
                finished_at: OffsetDateTime::UNIX_EPOCH,
                environment: EnvironmentSnapshot::from_env(&self.ctx.env),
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
            }),
            selection,
            target: BackupTarget {
                parent_dir: self.target(),
                name: "backup".to_owned(),
            },
            options: self.options.clone(),
        }
    }

    pub async fn begin(&self) -> Result<BackupSession, BackupError> {
        // The engine spawns the backup.
        fn send<F: std::future::Future + Send>(future: F) -> F {
            future
        }
        let hook = Arc::clone(&self.hook);
        let wrap = move |inner| {
            let hook = Arc::clone(&hook);
            Box::new(HookSink { inner, hook }) as Box<dyn ArchiveSink>
        };
        let tools = Tools {
            branches: &FakeBranches,
            wrap: &wrap,
            keep_awake: phase_tests::fake_awake,
        };
        send(begin_with(self.request(), &self.ctx, &tools)).await
    }

    /// The whole backup.
    pub async fn run(&self) -> Result<BackupResult, BackupError> {
        finalize(self.begin().await?, &self.ctx).await
    }

    /// Names in the target folder, sorted.
    pub fn in_target(&self) -> Vec<String> {
        names_in(&self.target())
    }

    /// Whether [`SECRET`] is in any file below the test folder, except the final or
    /// kept container `but`.
    pub fn secret_left(&self, but: Option<&Path>) -> bool {
        fn search(dir: &Path, but: Option<&Path>) -> bool {
            fs::read_dir(dir).unwrap().any(|entry| {
                let path = entry.unwrap().path();
                if Some(path.as_path()) == but {
                    return false;
                }
                if path.is_dir() {
                    return search(&path, but);
                }
                // One that is held exclusively is not ours.
                let content = fs::read(&path).unwrap_or_default();
                content
                    .windows(SECRET.len())
                    .any(|window| window == SECRET.as_bytes())
            })
        }
        search(self.root(), but)
    }

    /// Messages of `Event::Log` so far.
    pub fn logged(&mut self) -> Vec<String> {
        let mut messages = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            if let Event::Log { message, .. } = event {
                messages.push(message);
            }
        }
        messages
    }
}

pub(super) fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The files of a container, zip or folder, with `/` in the paths, sorted.
pub(super) fn contents(container: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    if container.is_dir() {
        fn visit(dir: &Path, prefix: &str, files: &mut Vec<(String, Vec<u8>)>) {
            for name in names_in(dir) {
                let path = to_extended(&dir.join(&name));
                let name = format!("{prefix}{name}");
                if path.is_dir() {
                    visit(&path, &format!("{name}/"), files);
                } else {
                    files.push((name, fs::read(&path).unwrap()));
                }
            }
        }
        visit(container, "", &mut files);
    } else {
        let mut zip = zip::ZipArchive::new(fs::File::open(container).unwrap()).unwrap();
        for i in 0..zip.len() {
            let mut file = zip.by_index(i).unwrap();
            if file.is_file() {
                let mut content = Vec::new();
                file.read_to_end(&mut content).unwrap();
                files.push((file.name().unwrap().into_owned(), content));
            }
        }
    }
    files.sort();
    files
}

/// `manifest.json` of a container, checked against the schema.
pub(super) fn manifest(container: &Path) -> BackupManifest {
    // Only this file: others may be damaged.
    let json = if container.is_dir() {
        fs::read(container.join("manifest.json")).unwrap()
    } else {
        let mut zip = zip::ZipArchive::new(fs::File::open(container).unwrap()).unwrap();
        let mut json = Vec::new();
        let mut file = zip.by_name("manifest.json").unwrap();
        file.read_to_end(&mut json).unwrap();
        json
    };
    let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let errors = schema_check::validate(&crate::manifest_json_schema(), &value);
    assert!(errors.is_empty(), "{errors:?}");
    serde_json::from_value(value).unwrap()
}

/// Checks that the manifest lists exactly the files of the container, with their hashes.
pub(super) fn assert_consistent(container: &Path) -> BackupManifest {
    let manifest = manifest(container);
    let mut listed: Vec<(String, u64, String)> = Vec::new();
    for entry in &manifest.entries {
        if let Some(hash) = &entry.blake3 {
            listed.push((entry.archive_path.clone(), entry.size, hash.clone()));
        }
    }
    for file in manifest.exports.iter().flat_map(|e| &e.files) {
        listed.push((file.archive_path.clone(), file.size, file.blake3.clone()));
    }
    for finding in &manifest.findings {
        if let (Some(path), Some(size), Some(hash)) =
            (&finding.archive_path, finding.size, &finding.blake3)
        {
            listed.push((path.clone(), size, hash.clone()));
        }
    }
    listed.sort();
    let mut saved: Vec<(String, u64, String)> = contents(container)
        .into_iter()
        // The manifest itself, the journal, the report, README and the log are not listed.
        .filter(|(name, _)| name.contains('/') && !name.starts_with("logs/"))
        .map(|(name, content)| {
            let hash = blake3::hash(&content).to_hex().to_string();
            (name, content.len() as u64, hash)
        })
        .collect();
    saved.sort();
    assert_eq!(listed, saved);
    assert_eq!(manifest.totals.files, saved.len() as u64);
    manifest
}
