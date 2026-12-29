#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sk_core::fs::VolumeInfo;
use tempfile::TempDir;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

use super::claims::restored_name;
use super::*;
use crate::{open, BackupSource};

mod backup;
mod collisions;
mod conflicts;
mod places;
mod speed;
mod unsaved;

pub(crate) const ID: &str = "3fa2c9e01b7d44aa";
pub(crate) const OTHER: &str = "91bd0f7e2c3a1188";
/// Time of the saved files, unless a test needs another one.
pub(crate) const SAVED: OffsetDateTime = time::macros::datetime!(2026-01-10 12:00:00 UTC);

/// A backup folder and a computer to restore to, both in a temporary folder.
pub(crate) struct Pc {
    pub dir: TempDir,
    pub env: Environment,
    pub manifest: Value,
    pub free: u64,
    /// Folders whose volume was asked for.
    asked: RefCell<Vec<PathBuf>>,
}

/// An existing file.
pub(crate) struct Put {
    pub path: PathBuf,
}

impl Pc {
    pub fn new() -> Self {
        let dir = crate::tests::temp();
        let env = Environment::fake(&dir.path().join("pc"));
        fs::create_dir_all(
            env.known_folder(sk_core::env::KnownFolder::Documents)
                .unwrap(),
        )
        .unwrap();
        let mut manifest = crate::tests::manifest();
        manifest["environment"] =
            serde_json::to_value(sk_core::model::EnvironmentSnapshot::from_env(&env)).unwrap();
        for list in ["findings", "entries", "exports"] {
            manifest[list] = json!([]);
        }
        let mut pc = Self {
            dir,
            env,
            manifest,
            free: u64::MAX,
            asked: RefCell::default(),
        };
        pc.finding(ID, r"{DOCUMENTS}\Game");
        pc
    }

    pub fn push(&mut self, list: &str, value: Value) -> &mut Value {
        let list = self.manifest[list].as_array_mut().unwrap();
        list.push(value);
        list.last_mut().unwrap()
    }

    pub fn finding(&mut self, id: &str, root: &str) -> &mut Value {
        let target = json!({ "kind": "file_set", "root": root, "include": [], "exclude": [] });
        self.push(
            "findings",
            json!({
                "id": id, "title": id, "category": "game_save", "target": target,
                "sensitivity": "none", "status": "complete"
            }),
        )
    }

    /// An entry of any kind, not in the backup folder.
    pub fn entry(&mut self, id: &str, kind: &str, name: &str, content: &str) -> &mut Value {
        let hash = (kind == "file").then(|| blake3::hash(content.as_bytes()).to_hex());
        let hash = hash.map(|hash| hash.to_string());
        self.push(
            "entries",
            json!({
                "finding_id": id, "kind": kind, "source": r"{DOCUMENTS}\Game",
                "archive_path": format!("files/{id}/{name}"), "original_name": null,
                "size": content.len(), "mtime": SAVED.format(&Rfc3339).unwrap(), "ctime": null,
                "attributes": [], "blake3": hash, "flags": []
            }),
        )
    }

    /// A saved file.
    pub fn save(&mut self, id: &str, name: &str, content: &str) -> &mut Value {
        let path = self.backup().join("files").join(id).join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
        self.entry(id, "file", name, content)
    }

    /// Saves an export: the paths of its files below `system/`, as they are in the backup, and
    /// their contents.
    pub fn export(&mut self, id: &str, exporter: &str, files: &[(&str, &[u8])]) -> &mut Value {
        let target = json!({ "kind": "system_export", "exporter_id": exporter, "params": {} });
        self.finding(id, "{HOME}")["target"] = target;
        let files: Vec<Value> = files
            .iter()
            .map(|(path, content)| {
                let path = format!("system/{path}");
                let at = self.backup().join(&path);
                fs::create_dir_all(at.parent().unwrap()).unwrap();
                fs::write(at, content).unwrap();
                json!({
                    "archive_path": path, "original_name": null, "size": content.len(),
                    "blake3": blake3::hash(content).to_hex().to_string()
                })
            })
            .collect();
        self.push(
            "exports",
            json!({
                "finding_id": id, "exporter_id": exporter, "params": {}, "files": files,
                "status": "complete", "elevated": false
            }),
        )
    }

    pub fn backup(&self) -> PathBuf {
        self.dir.path().join("backup")
    }

    /// Path in the folder of the finding [`ID`].
    pub fn at(&self, names: &str) -> PathBuf {
        let documents = self.env.known_folder(sk_core::env::KnownFolder::Documents);
        let mut path = documents.unwrap().join("Game");
        path.extend(names.split('/').filter(|name| !name.is_empty()));
        path
    }

    /// A file on this computer, `age` older than the saved ones.
    pub fn put(&self, names: &str, content: &str, age: Duration) -> Put {
        let path = self.at(names);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        let put = Put { path };
        put.set_time(SAVED - age);
        put
    }

    pub fn open(&self) -> OpenedBackup {
        fs::create_dir_all(self.backup()).unwrap();
        fs::write(
            self.backup().join("manifest.json"),
            self.manifest.to_string(),
        )
        .unwrap();
        open(BackupSource {
            path: self.backup(),
            passphrase: None,
        })
        .unwrap()
    }

    pub fn try_plan(
        &self,
        backup: &OpenedBackup,
        opts: &PlanOptions,
    ) -> Result<RestorePlan, RestoreError> {
        build::plan(backup, &self.env, opts, &|path| {
            self.asked.borrow_mut().push(path.to_path_buf());
            Ok(self.volume(path))
        })
    }

    /// Everything is one volume, except folders named `mounted…`.
    pub fn volume(&self, path: &Path) -> VolumeInfo {
        let mounted = |path: &&Path| {
            let name = path.file_name();
            name.is_some_and(|name| name.to_string_lossy().starts_with("mounted"))
        };
        let root = path.ancestors().find(mounted).unwrap_or(Path::new("/"));
        VolumeInfo {
            root: root.to_path_buf(),
            fs_name: None,
            remote: false,
            free_bytes: self.free,
            system: false,
            system_disk: false,
        }
    }

    /// Plans, and checks that nothing changes on the disk.
    pub fn plan_with(&self, opts: &PlanOptions) -> RestorePlan {
        let backup = self.open();
        let before = snapshot(self.dir.path());
        let plan = self.try_plan(&backup, opts).unwrap();
        assert_eq!(snapshot(self.dir.path()), before);
        plan
    }

    pub fn plan(&self, strategy: ConflictStrategy) -> RestorePlan {
        self.plan_with(&PlanOptions {
            default_strategy: strategy,
            ..Default::default()
        })
    }
}

impl Put {
    pub fn set_time(&self, mtime: OffsetDateTime) {
        let file = fs::File::options().write(true).open(&self.path).unwrap();
        file.set_modified(mtime.into()).unwrap();
    }
}

/// Paths, sizes and times of all that is in `root`; links are not followed.
pub(crate) fn snapshot(root: &Path) -> Vec<(PathBuf, u64, Option<std::time::SystemTime>)> {
    let mut out = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(folder).unwrap() {
            let path = item.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if meta.is_dir() {
                folders.push(path.clone());
            }
            out.push((path, meta.len(), meta.modified().ok()));
        }
    }
    out.sort();
    out
}

/// What the plan does with every entry of the first finding.
fn actions(plan: &RestorePlan) -> Vec<FileAction> {
    let entries = plan.findings[0].entries.iter();
    entries
        .map(|entry| entry.result.as_ref().unwrap().action.clone())
        .collect()
}

fn kinds(plan: &RestorePlan) -> Vec<Option<ConflictKind>> {
    let entries = plan.findings[0].entries.iter();
    let conflicts = entries.map(|entry| entry.result.as_ref().unwrap().conflict);
    conflicts.map(|c| c.map(|(kind, _)| kind)).collect()
}

pub(crate) fn id(text: &str) -> FindingId {
    serde_json::from_value(json!(text)).unwrap()
}

/// A folder link that needs no administrator rights.
#[cfg(windows)]
pub(crate) fn link_folder(link: &Path, target: &Path) {
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j"])
        .args([link, target])
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
}

#[cfg(not(windows))]
pub(crate) fn link_folder(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}
