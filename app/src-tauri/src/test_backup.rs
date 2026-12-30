//! A backup made by hand: a folder with a manifest.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sk_core::env::Environment;
use sk_core::model::EnvironmentSnapshot;

pub struct TestBackup {
    pub path: PathBuf,
    pub manifest: Value,
}

impl TestBackup {
    /// An empty one in the new folder `path`, made on the computer `env`.
    pub fn new(path: PathBuf, env: &Environment) -> Self {
        fs::create_dir_all(&path).unwrap();
        let id = "11111111-2222-3333-4444-555555555555";
        let manifest = json!({
            "format": "savekeeper-backup", "schema_version": 1, "status": "complete",
            "backup_id": id, "scan_id": id, "app_version": "1.0.0",
            "created_at": "2026-09-28T14:30:00Z", "finished_at": "2026-09-28T14:31:00Z",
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

    fn finding(&mut self, id: &str, title: &str, target: Value) {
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
            self.write(&path, content);
            let value = json!({
                "finding_id": id, "kind": "file", "source": root, "archive_path": path,
                "original_name": null, "size": content.len(), "mtime": "2026-01-10T12:00:00Z",
                "ctime": null, "attributes": [], "blake3": hash(content), "flags": []
            });
            self.push("entries", value);
        }
    }

    /// The finding `id` about a registry key whose values are not in the backup.
    pub fn registry(&mut self, id: &str, hive: &str, key: &str) {
        let target = json!({ "kind": "registry", "hive": hive, "key": key, "recursive": true });
        self.finding(id, key, target);
    }

    /// The finding `id` with an export; `files` are in `system/<exporter>/`.
    pub fn export(&mut self, id: &str, exporter: &str, status: &str, files: &[(&str, &str)]) {
        let target = json!({ "kind": "system_export", "exporter_id": exporter, "params": {} });
        self.finding(id, exporter, target);
        let files = files.iter().map(|(name, content)| {
            let path = format!("system/{exporter}/{name}");
            self.write(&path, content);
            json!({
                "archive_path": path, "original_name": null, "size": content.len(),
                "blake3": hash(content)
            })
        });
        let files: Vec<Value> = files.collect();
        let value = json!({
            "finding_id": id, "exporter_id": exporter, "params": {}, "files": files,
            "status": status, "elevated": false
        });
        self.push("exports", value);
    }

    /// The finding `id` with the list of winget.
    pub fn programs(&mut self, id: &str, packages: &[&str]) {
        let packages: Vec<_> = packages
            .iter()
            .map(|id| json!({ "PackageIdentifier": id }))
            .collect();
        let list = json!({
            "Sources": [{ "Packages": packages, "SourceDetails": { "Name": "winget" } }]
        });
        self.export(
            id,
            "winget",
            "complete",
            &[("winget.json", &list.to_string())],
        );
    }

    fn write(&self, archive_path: &str, content: &str) {
        let path = self.path.join(archive_path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    /// Writes the manifest and returns the path for `restore_open`.
    pub fn finish(&self) -> String {
        write_manifest(&self.path, &self.manifest);
        self.path.to_str().unwrap().to_owned()
    }
}

fn write_manifest(folder: &Path, manifest: &Value) {
    fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
}

fn hash(content: &str) -> String {
    blake3::hash(content.as_bytes()).to_hex().to_string()
}
