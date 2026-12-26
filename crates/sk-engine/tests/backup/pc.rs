//! A computer under `target/tmp` to back up, and what is in the backups of it.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use sk_backup::{BackupManifest, BackupTarget};
use sk_core::config::{BackupFormat, Config};
use sk_core::env::Environment;
use sk_core::model::{
    Category, CollectorToggles, EnvironmentSnapshot, Finding, FindingId, LlmMode, RegHive,
    ScanOptionsSnapshot, ScanReport, Sensitivity, Target, TargetStats, Totals,
};
use sk_core::registry::{MemRegistry, RegData};
use sk_core::template::PathTemplate;
use sk_core::win::elevation::MockBroker;
use sk_engine::BackupJob;
use tempfile::TempDir;
use time::OffsetDateTime;

pub const FORMATS: [BackupFormat; 2] = [BackupFormat::Zip, BackupFormat::Dir];

/// Relative path with `/` → content.
pub type Files = BTreeMap<String, Vec<u8>>;

pub struct Pc {
    dir: TempDir,
    pub env: Environment,
    pub config: Config,
}

impl Pc {
    /// With empty known folders.
    pub fn new() -> Self {
        Self::build(|dir| {
            let env = Environment::fake(dir);
            for folder in env.known_folders.values() {
                fs::create_dir_all(folder).unwrap();
            }
            env
        })
    }

    /// `fixtures/profiles/<name>.yaml` (SPEC-12 §4.3).
    pub fn fixture(name: &str) -> Self {
        Self::build(|dir| sk_testkit::materialize_profile(name, dir).unwrap())
    }

    fn build(make: impl FnOnce(&Path) -> Environment) -> Self {
        // On the drive of the repository, not in the profile of the developer.
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        let base = std::path::absolute(base).unwrap();
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("sk-job-")
            .tempdir_in(&base)
            .unwrap();
        fs::create_dir(dir.path().join("target")).unwrap();
        let mut env = make(&dir.path().join("pc"));
        // The fake environment has the drive `C:`, which exists: a scan with the real file
        // system would walk it and find the files of the developer.
        env.drives.clear();
        let mut config = Config::default();
        config.backup.compression_level = 1;
        Self { dir, env, config }
    }

    pub fn root(&self) -> PathBuf {
        self.dir.path().join("pc")
    }

    pub fn target(&self) -> PathBuf {
        self.dir.path().join("target")
    }

    pub fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    pub fn path(&self, template: &str) -> PathBuf {
        PathTemplate::parse(template)
            .unwrap()
            .resolve(&self.env, &Default::default())
            .remove(0)
    }

    pub fn write(&self, template: &str, content: &[u8]) -> PathBuf {
        let path = self.path(template);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub fn set(&self, root: &str) -> Finding {
        self.set_without(root, &[])
    }

    /// Without what matches `exclude`, as the findings of the rules.
    pub fn set_without(&self, root: &str, without: &[&str]) -> Finding {
        finding(Target::FileSet {
            root: PathTemplate::parse(root).unwrap(),
            resolved: self.path(root),
            include: vec![],
            exclude: without.iter().map(ToString::to_string).collect(),
        })
    }

    pub fn file(&self, path: &str) -> Finding {
        finding(Target::File {
            path: PathTemplate::parse(path).unwrap(),
            resolved: self.path(path),
        })
    }

    /// The report as the CLI gets it: from a file.
    pub fn report(&self, findings: &[Finding]) -> Arc<ScanReport> {
        let report = ScanReport {
            schema_version: ScanReport::SCHEMA_VERSION,
            scan_id: "11111111-2222-3333-4444-555555555555".parse().unwrap(),
            app_version: "1.0.0".to_owned(),
            started_at: OffsetDateTime::UNIX_EPOCH,
            finished_at: OffsetDateTime::UNIX_EPOCH,
            environment: EnvironmentSnapshot::from_env(&self.env),
            options: ScanOptionsSnapshot {
                roots: vec![],
                collectors: CollectorToggles::default(),
                llm: LlmMode::Off,
                max_depth: None,
                drives: None,
                exclude_digest: None,
            },
            findings: findings.to_vec(),
            unknown_summaries: vec![],
            issues: vec![],
            totals: Totals::default(),
            owner: self.env.owner_tag(),
        };
        let json = serde_json::to_string(&report).unwrap();
        Arc::new(ScanReport::from_json(&json).unwrap())
    }

    /// A job that starts no process and asks nobody for administrator rights.
    pub fn job(&self) -> BackupJob {
        BackupJob::new(Arc::new(self.config.clone()), self.data(), self.env.clone())
            .with_registry(Arc::new(registry()))
            .with_elevation(Arc::new(MockBroker::new()))
    }

    pub fn backup_target(&self) -> BackupTarget {
        BackupTarget {
            parent_dir: self.target(),
            name: "backup".to_owned(),
        }
    }

    /// Names in the target folder, sorted.
    pub fn in_target(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.target())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

/// One key with one value, without subkeys.
pub fn registry_finding() -> Finding {
    finding(Target::Registry {
        hive: RegHive::Hkcu,
        key: r"Software\Flat".to_owned(),
        recursive: false,
    })
}

fn registry() -> MemRegistry {
    let mut registry = MemRegistry::new();
    let value = RegData::String("value of the key".to_owned());
    registry.set_value(RegHive::Hkcu, r"Software\Flat", "name", value);
    registry
}

pub fn export(exporter_id: &str) -> Finding {
    finding(Target::SystemExport {
        exporter_id: exporter_id.to_owned(),
        params: serde_json::json!({}),
    })
}

fn finding(target: Target) -> Finding {
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::AppConfig,
        app: None,
        title: "test".to_owned(),
        evidence: vec![],
        stats: Some(TargetStats {
            total_bytes: 1000,
            file_count: 1,
            dir_count: 0,
            newest_mtime: None,
            oldest_mtime: None,
            locked_files: 0,
            cloud_only_bytes: 0,
            cloud_only_files: 0,
            largest_file_bytes: None,
            truncated: false,
        }),
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: true,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

/// Modification time, creation time, read-only, size and blake3 of everything in a folder.
pub type Snapshot = BTreeMap<
    PathBuf,
    (
        SystemTime,
        Option<SystemTime>,
        bool,
        u64,
        Option<blake3::Hash>,
    ),
>;

pub fn snapshot(dir: &Path) -> Snapshot {
    let mut entries = Snapshot::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        let hash = if meta.is_dir() {
            entries.extend(snapshot(&path));
            None
        } else {
            Some(blake3::hash(&fs::read(&path).unwrap()))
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

/// The files of a container.
pub fn contents(container: &Path) -> Files {
    if container.is_dir() {
        return tree(container);
    }
    unzip(File::open(container).unwrap())
}

pub fn unzip(archive: impl Read + std::io::Seek) -> Files {
    let mut files = Files::new();
    let mut zip = zip::ZipArchive::new(archive).unwrap();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        if file.is_file() {
            let mut content = Vec::new();
            file.read_to_end(&mut content).unwrap();
            files.insert(file.name().unwrap().into_owned(), content);
        }
    }
    files
}

/// The files below a folder.
pub fn tree(dir: &Path) -> Files {
    fn visit(dir: &Path, prefix: &str, files: &mut Files) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.path().is_dir() {
                visit(&entry.path(), &format!("{name}/"), files);
            } else {
                files.insert(name, fs::read(entry.path()).unwrap());
            }
        }
    }
    let mut files = Files::new();
    visit(dir, "", &mut files);
    files
}

pub fn manifest(files: &Files) -> BackupManifest {
    serde_json::from_slice(&files["manifest.json"]).unwrap()
}

pub fn text(files: &Files, name: &str) -> String {
    String::from_utf8(files[name].clone()).unwrap()
}

/// Checks that the backup has exactly the bytes of the files at the source, but those with
/// one of `skipped` in the path, and that the manifest says so.
pub fn assert_saved(files: &Files, findings: &[&Finding], skipped: &[&str]) {
    let mut expected = Files::new();
    for finding in findings {
        let folder = format!("files/{}", finding.id.as_str());
        match &finding.target {
            Target::File { resolved, .. } => {
                let name = resolved.file_name().unwrap().to_string_lossy();
                expected.insert(format!("{folder}/{name}"), fs::read(resolved).unwrap());
            }
            Target::FileSet { resolved, .. } => {
                let source = tree(resolved);
                assert!(!source.is_empty());
                let kept = source
                    .into_iter()
                    .filter(|(name, _)| !skipped.iter().any(|part| name.contains(part)));
                expected.extend(kept.map(|(name, content)| (format!("{folder}/{name}"), content)));
            }
            _ => panic!("not files"),
        }
    }
    let saved: Files = files
        .iter()
        .filter(|(name, _)| name.starts_with("files/"))
        .map(|(name, content)| (name.clone(), content.clone()))
        .collect();
    assert_eq!(
        saved.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>()
    );
    assert!(saved == expected, "the content differs");

    let listed: BTreeMap<String, String> = manifest(files)
        .entries
        .into_iter()
        .filter_map(|e| Some((e.archive_path, e.blake3?)))
        .collect();
    let hashed = |(name, content): (String, Vec<u8>)| (name, blake3::hash(&content).to_string());
    assert_eq!(listed, saved.into_iter().map(hashed).collect());
}
