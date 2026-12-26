#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{json, Value};
use sk_backup::{BackupManifest, BackupStatus};
use sk_core::env::{
    CloudProvider, CloudRoot, DriveInfo, DriveKind, Environment, InstalledGame, KnownFolder,
    LauncherInfo, StoreUser,
};

use super::*;
use crate::plan::PlanWarning;

mod protected;
mod sources;

const ID: &str = "3fa2c9e01b7d44aa";
const OTHER: &str = "91bd0f7e2c3a1188";
/// An absolute root; no test looks what is there.
const ROOT: &str = if cfg!(windows) { r"C:\" } else { "/" };

/// Every path has itself as the real one, except for the listed.
#[derive(Default)]
struct FakeDisk {
    links: Vec<(PathBuf, PathBuf)>,
    /// Folders that cannot be looked up, with all that is in them.
    errors: Vec<(PathBuf, io::ErrorKind)>,
    text: Option<String>,
    lookups: AtomicUsize,
}

impl Disk for FakeDisk {
    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        self.lookups.fetch_add(1, Ordering::Relaxed);
        for (folder, error) in &self.errors {
            if path.starts_with(folder) {
                return Err((*error).into());
            }
        }
        for (link, real) in &self.links {
            if let Ok(rest) = path.strip_prefix(link) {
                return Ok(real.join(rest));
            }
        }
        Ok(path.to_path_buf())
    }

    fn text(&self, _: &Path) -> Option<String> {
        self.text.clone()
    }
}

/// `base` and names separated by `/`.
fn at(base: impl AsRef<Path>, names: &str) -> PathBuf {
    let mut path = base.as_ref().to_path_buf();
    path.extend(names.split('/').filter(|name| !name.is_empty()));
    path
}

fn env() -> Environment {
    Environment::fake(Path::new(ROOT))
}

fn home(names: &str) -> PathBuf {
    at(at(ROOT, "Users/user"), names)
}

fn drive(letter: char, kind: DriveKind, serial: Option<u32>) -> DriveInfo {
    DriveInfo {
        letter,
        kind,
        volume_serial: serial,
        ..env().drives.remove(0)
    }
}

fn set(root: &str) -> Value {
    json!({ "kind": "file_set", "root": root, "include": [], "exclude": [] })
}

fn finding(id: &str, target: Value) -> Value {
    json!({
        "id": id, "title": "Title", "category": "game_save", "target": target,
        "sensitivity": "none", "status": "complete"
    })
}

fn game_app(ids: Value) -> Value {
    json!({
        "id": "game", "name": "Game", "kind": "game", "source_ids": ids, "installed": true,
        "process_names": []
    })
}

/// A manifest from this environment.
fn manifest_of(env: &Environment, findings: Vec<Value>) -> BackupManifest {
    let mut manifest = crate::tests::manifest();
    manifest["environment"] =
        serde_json::to_value(sk_core::model::EnvironmentSnapshot::from_env(env)).unwrap();
    manifest["findings"] = json!(findings);
    serde_json::from_value(manifest).unwrap()
}

fn entry(archive_path: &str, original: Option<&str>) -> ManifestEntry {
    let mut entry = crate::tests::manifest()["entries"][0].take();
    entry["archive_path"] = json!(format!("files/{ID}/{archive_path}"));
    entry["original_name"] = json!(original);
    serde_json::from_value(entry).unwrap()
}

fn map_all(manifest: &BackupManifest, env: &Environment, disk: &FakeDisk) -> Vec<MappedFinding> {
    let alt_roots = BTreeMap::new();
    let mut mapper = Mapper::new(manifest, env, &alt_roots, disk);
    manifest
        .findings
        .iter()
        .map(|f| mapper.finding(f))
        .collect()
}

/// Maps one finding of a backup from the same computer.
fn map(target: Value, env: &Environment) -> MappedFinding {
    let manifest = manifest_of(env, vec![finding(ID, target)]);
    map_all(&manifest, env, &FakeDisk::default()).remove(0)
}

fn unresolved(reason: UnresolvedReason) -> PlanStatus {
    PlanStatus::Unresolved { reason }
}

fn blocked() -> PlanStatus {
    PlanStatus::Blocked {
        reason: BlockReason::ProtectedLocation,
    }
}

#[test]
fn templates_follow_the_new_profile() {
    let mut env = env();
    env.known_folders
        .insert(KnownFolder::AppData, at(ROOT, "Users/new/AppData/Roaming"));
    let mapped = map(set(r"{APPDATA}\Game"), &env);
    assert_eq!(mapped.status, PlanStatus::Ready);
    let root = at(ROOT, "Users/new/AppData/Roaming/Game");
    assert_eq!(mapped.target_root.as_deref(), Some(root.as_path()));

    let (disk, alt) = (FakeDisk::default(), BTreeMap::new());
    let manifest = manifest_of(&env, Vec::new());
    let mut mapper = Mapper::new(&manifest, &env, &alt, &disk);
    let file = mapper.entry(&root, &entry("SL2/a.sl2", None)).unwrap();
    assert_eq!(file, at(&root, "SL2/a.sl2"));
}

#[test]
fn a_single_file_goes_to_its_folder() {
    let mapped = map(
        json!({ "kind": "file", "path": r"{HOME}\.gitconfig" }),
        &env(),
    );
    assert_eq!(mapped.status, PlanStatus::Ready);
    assert_eq!(mapped.target_root, Some(home("")));
    let mapped = map(json!({ "kind": "file", "path": "{HOME}" }), &env());
    assert_eq!(mapped.status, unresolved(UnresolvedReason::UnknownPlace));
}

#[test]
fn names_are_as_they_were() {
    let cases = [
        ("CON~sk/a.~sk", Some("CON/a."), vec!["CON", "a."]),
        // Windows may read these as `..`.
        (
            "...~sk/ ~sk/x~sk",
            Some(".../ /x."),
            vec!["...~sk", " ~sk", "x."],
        ),
        (".. ~sk/x", Some(".. /x"), vec![".. ~sk", "x"]),
        // Not possible in NTFS.
        ("a%3F", Some("a?"), vec!["a%3F"]),
        // Another number of names.
        ("a/b.~sk", Some("b."), vec!["a", "b.~sk"]),
        ("a.~sk", Some("x/y/a."), vec!["a.~sk"]),
        ("a/b", None, vec!["a", "b"]),
    ];
    for (path, original, expected) in cases {
        assert_eq!(names::relative(&entry(path, original)), expected, "{path}");
    }
    let mut link = entry("x", None);
    link.archive_path = format!("files/{ID}");
    assert!(names::relative(&link).is_empty());
}

#[test]
fn missing_places_are_unresolved() {
    let missing = |app: &str| {
        unresolved(UnresolvedReason::ProgramMissing {
            app: app.to_owned(),
        })
    };
    let unknown = || unresolved(UnresolvedReason::UnknownPlace);
    let mut env = env();
    env.known_folders.remove(&KnownFolder::SavedGames);
    env.drives.push(drive('E', DriveKind::CdRom, None));
    let letter = |letter| unresolved(UnresolvedReason::DriveMissing { letter });
    for (root, status) in [
        (r"{STEAM}\userdata\1\2", missing("Steam")),
        (r"{GAME_DIR}\Saves", missing("Title")),
        (r"{PACKAGE:A.B}\LocalState", missing("A.B")),
        (
            r"{ONEDRIVE}\x",
            unresolved(UnresolvedReason::OneDriveMissing),
        ),
        (r"{DRIVE:D}\x", letter('D')),
        (r"{DRIVE:E}\x", letter('E')),
        (r"{SAVED_GAMES}\x", unknown()),
        (r"{DRIVE:*}\x", unknown()),
        (r"{APPDATA}\{STEAM_USERID}", unknown()),
        // The scanner writes no such ones, except for network folders; looking there would
        // send the name and password hash of the user to that computer.
        (r"\\server\share\x", unknown()),
        (r"\\?\C:\Windows", unknown()),
        (r"C:\Windows", unknown()),
        (r"folder\x", unknown()),
        (r"{HOME}\.. \x", unknown()),
        (r"{HOME}\...\x", unknown()),
        (r"{HOME}\C:\x", unknown()),
        (r"{HOME}\x::$INDEX_ALLOCATION", unknown()),
    ] {
        let mapped = map(set(root), &env);
        assert_eq!(mapped.status, status, "{root}");
        assert_eq!(mapped.target_root, None, "{root}");
    }
}

#[test]
fn other_targets_have_no_folder() {
    let registry =
        |hive: &str| json!({ "kind": "registry", "hive": hive, "key": "X", "recursive": true });
    let foreign = PlanStatus::Blocked {
        reason: BlockReason::ForeignHive,
    };
    let export = json!({ "kind": "system_export", "exporter_id": "winget", "params": {} });
    for (target, status) in [
        (registry("hkcu"), PlanStatus::Ready),
        (registry("hklm"), foreign),
        (export, PlanStatus::Ready),
    ] {
        assert_eq!(map(target, &env()), MappedFinding::new(status));
    }
}

#[test]
fn a_chosen_folder_wins() {
    let env = env();
    let manifest = manifest_of(
        &env,
        vec![
            finding(ID, set(r"{STEAM}\x")),
            finding(OTHER, set("{WINDIR}")),
        ],
    );
    let choose = |folder: PathBuf| {
        let (first, second) = (&manifest.findings[0], &manifest.findings[1]);
        let alt = BTreeMap::from([
            (first.id.clone(), folder.clone()),
            (second.id.clone(), folder),
        ]);
        let disk = FakeDisk::default();
        let mut mapper = Mapper::new(&manifest, &env, &alt, &disk);
        let mapped = mapper.finding(first);
        assert_eq!(mapper.finding(second), mapped);
        mapped
    };
    let mapped = choose(at(ROOT, "Users/x/../user/./Desktop"));
    assert_eq!(mapped.status, PlanStatus::Ready);
    assert_eq!(mapped.target_root, Some(home("Desktop")));

    let windows = at(ROOT, "Users").join("..").join("windows");
    assert_eq!(choose(windows).status, blocked());
    let invalid = PlanStatus::Blocked {
        reason: BlockReason::InvalidPath,
    };
    let dots = at(ROOT, "a/.. /b");
    for folder in [PathBuf::new(), PathBuf::from("x"), at(ROOT, "a:b/c"), dots] {
        assert_eq!(choose(folder.clone()).status, invalid, "{folder:?}");
    }
    #[cfg(windows)]
    for folder in [r"C:x", r"\x", r"\\.\C:\x", r"\\?\GLOBALROOT\Device\x"] {
        assert_eq!(choose(PathBuf::from(folder)).status, invalid, "{folder}");
    }
}

/// NFR-13-01: the mapping is a small part of 10 s, and a folder is looked up once.
#[test]
fn a_hundred_thousand_files_are_fast() {
    let env = env();
    let manifest = manifest_of(&env, vec![finding(ID, set(r"{APPDATA}\Game"))]);
    let first = entry("x", None);
    let entries: Vec<ManifestEntry> = (0..100_000)
        .map(|i| ManifestEntry {
            archive_path: format!("files/{ID}/folder {}/{}/file {i}.dat", i % 100, i % 1000),
            ..first.clone()
        })
        .collect();
    let (disk, alt) = (FakeDisk::default(), BTreeMap::new());
    let start = std::time::Instant::now();
    let mut mapper = Mapper::new(&manifest, &env, &alt, &disk);
    let root = mapper.finding(&manifest.findings[0]).target_root.unwrap();
    for entry in &entries {
        mapper.entry(&root, entry).unwrap();
    }
    let elapsed = start.elapsed();
    println!("{elapsed:?}");
    assert!(elapsed.as_secs() < 10, "{elapsed:?}");
    let lookups = disk.lookups.load(Ordering::Relaxed);
    assert!(lookups < 1_200, "{lookups}");
}
