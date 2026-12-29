//! A `dir` backup made by hand, for the tests of `restore` in this crate and in `tests/`.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sk_core::env::Environment;
use sk_core::model::EnvironmentSnapshot;
use tempfile::TempDir;

/// On the drive of the repository, not in the profile of the developer.
pub fn temp() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    let base = std::path::absolute(base).unwrap();
    fs::create_dir_all(&base).unwrap();
    let mut builder = tempfile::Builder::new();
    builder.prefix("sk-restore-cli-").tempdir_in(base).unwrap()
}

pub struct Saved {
    pub path: PathBuf,
    pub manifest: Value,
}

impl Saved {
    /// An empty backup in the new folder `path`, made on the computer `env`.
    pub fn new(path: PathBuf, env: &Environment) -> Self {
        fs::create_dir_all(&path).unwrap();
        let id = "11111111-2222-3333-4444-555555555555";
        let manifest = json!({
            "format": "savekeeper-backup", "schema_version": 1, "status": "complete",
            "backup_id": id, "scan_id": id, "app_version": "1.0.0",
            "created_at": "2026-09-28T14:30:00Z", "finished_at": "2026-09-28T14:30:00Z",
            "environment": EnvironmentSnapshot::from_env(env),
            "container": { "format": "dir", "encrypted": false, "compression_level": 1 },
            "findings": [], "entries": [], "exports": [], "locked": [], "errors": [],
            "totals": { "files": 0, "bytes": 0, "archive_bytes": 0, "locked": 0, "errors": 0 },
            "verification": {
                "performed": false, "ok": false, "checked_files": 0, "mismatches": []
            },
        });
        Self { path, manifest }
    }

    fn push(&mut self, list: &str, value: Value) {
        self.manifest[list].as_array_mut().unwrap().push(value);
    }

    /// The finding `id` with `target`.
    pub fn finding(&mut self, id: &str, title: &str, target: Value) {
        let value = json!({
            "id": id, "title": title, "category": "game_save", "target": target,
            "sensitivity": "none", "status": "complete"
        });
        self.push("findings", value);
    }

    /// The finding `id` with files of the folder `root`, a template.
    pub fn files(&mut self, id: &str, title: &str, root: &str, files: &[(&str, &str)]) {
        let target = json!({ "kind": "file_set", "root": root, "include": [], "exclude": [] });
        self.finding(id, title, target);
        for (name, content) in files {
            let path = format!("files/{id}/{name}");
            self.write(&path, content.as_bytes());
            let value = json!({
                "finding_id": id, "kind": "file", "source": root, "archive_path": path,
                "original_name": null, "size": content.len(), "mtime": "2026-01-10T12:00:00Z",
                "ctime": null, "attributes": [], "blake3": hash(content.as_bytes()), "flags": []
            });
            self.push("entries", value);
        }
    }

    /// The finding `id` with an export; `files` are in `system/<exporter>/`.
    pub fn export(&mut self, id: &str, exporter: &str, status: &str, files: &[(&str, &str)]) {
        let target = json!({ "kind": "system_export", "exporter_id": exporter, "params": {} });
        self.finding(id, exporter, target);
        if status != "complete" {
            let findings = self.manifest["findings"].as_array_mut().unwrap();
            findings.last_mut().unwrap()["status"] = "failed".into();
        }
        let files = files.iter().map(|(name, content)| {
            let path = format!("system/{exporter}/{name}");
            self.write(&path, content.as_bytes());
            json!({
                "archive_path": path, "original_name": null, "size": content.len(),
                "blake3": hash(content.as_bytes())
            })
        });
        let files: Vec<Value> = files.collect();
        let value = json!({
            "finding_id": id, "exporter_id": exporter, "params": {}, "files": files,
            "status": status, "elevated": false
        });
        self.push("exports", value);
    }

    fn write(&self, archive_path: &str, content: &[u8]) {
        let path = self.path.join(archive_path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// Writes the manifest.
    pub fn finish(&self) -> PathBuf {
        let manifest = self.manifest.to_string();
        fs::write(self.path.join("manifest.json"), manifest).unwrap();
        self.path.clone()
    }
}

pub fn hash(content: &[u8]) -> String {
    blake3::hash(content).to_hex().to_string()
}

/// Paths, contents and times of all that is in `root`.
pub fn snapshot(root: &Path) -> Vec<(PathBuf, Option<Vec<u8>>, Option<std::time::SystemTime>)> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for item in fs::read_dir(folder).unwrap() {
            let path = item.unwrap().path();
            let mtime = fs::symlink_metadata(&path).unwrap().modified().ok();
            let content = if path.is_dir() {
                folders.push(path.clone());
                None
            } else {
                Some(fs::read(&path).unwrap())
            };
            found.push((path, content, mtime));
        }
    }
    found.sort();
    found
}
