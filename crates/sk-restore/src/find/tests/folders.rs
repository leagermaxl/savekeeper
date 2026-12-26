//! Where backups are looked for, and which folders are backups.

use std::fs;

use super::*;
use crate::tests::{manifest, temp, zip_of};

/// The manifest as SaveKeeper writes it: compact, in the order of the fields.
pub(super) fn written_manifest() -> String {
    let manifest: sk_backup::BackupManifest = serde_json::from_value(manifest()).unwrap();
    serde_json::to_string(&manifest).unwrap()
}

/// A `dir` backup with only its manifest.
fn put_folder(path: &Path) {
    fs::create_dir_all(path).unwrap();
    fs::write(path.join("manifest.json"), written_manifest()).unwrap();
}

fn put_zip(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let manifest = written_manifest();
    fs::write(path, zip_of(&[("manifest.json", manifest.as_bytes())])).unwrap();
}

/// Paths below `root` with `/`, in the order of the list.
fn found_in(root: &Path) -> Vec<String> {
    let relative = |backup: FoundBackup| {
        let path = backup.path.strip_prefix(root).unwrap().to_str().unwrap();
        path.replace('\\', "/")
    };
    find_in(root).into_iter().map(relative).collect()
}

#[test]
fn the_root_and_its_folders_are_searched() {
    let dir = temp();
    for zip in [
        "SaveKeeper-A.zip",
        "Backups/savekeeper-b.ZIP",
        "Backups/renamed.zip",
        "Backups/deeper/SaveKeeper-C.zip",
        "Windows/SaveKeeper-D.zip",
        "PROGRAM FILES/SaveKeeper-E.zip",
        "Program Files (x86)/SaveKeeper-F.zip",
        "SaveKeeper-G.zip.partial",
        "Backups/SaveKeeper-H.zip.partial",
        "Backups/SaveKeeper-I.zip.age.partial",
        "SaveKeeper-J.tmp.partial/SaveKeeper-K.zip",
    ] {
        put_zip(&dir.path().join(zip));
    }
    for folder in [
        "any name",
        "Backups/SaveKeeper-L",
        "Backups/other",
        "SaveKeeper-M.partial",
        "Backups/SaveKeeper-N.PARTIAL",
        "Program Files",
    ] {
        put_folder(&dir.path().join(folder));
    }
    // Not files or folders with these names.
    fs::create_dir(dir.path().join("SaveKeeper-O.zip")).unwrap();
    assert_eq!(
        found_in(dir.path()),
        [
            "Backups/SaveKeeper-L",
            "Backups/savekeeper-b.ZIP",
            "SaveKeeper-A.zip",
            "any name"
        ]
    );
}

#[test]
fn a_folder_is_described_by_its_manifest() {
    let dir = temp();
    put_folder(&dir.path().join("copy"));
    let found = find_in(dir.path());
    let expected = FoundBackup {
        path: dir.path().join("copy"),
        size: 4,
        encrypted: false,
        finished_at: Some(OffsetDateTime::from_unix_timestamp(1_790_606_517).unwrap()),
        machine: Some("DESKTOP-01".to_owned()),
        status: Some(BackupStatus::Complete),
    };
    assert_eq!(found, [expected]);
    // The files of a backup copied to the root of a stick.
    let found = find_in(&dir.path().join("copy"));
    assert_eq!(found[0].path, dir.path().join("copy"));
}

#[test]
fn other_folders_are_skipped() {
    let dir = temp();
    for (name, manifest) in [
        ("extension", r#"{"manifest_version":3,"name":"x"}"#),
        ("format", r#"{"format":"other","status":"complete"}"#),
        ("list", "[1]"),
        ("empty", ""),
        ("damaged", r#"{"schema_version":1,"#),
    ] {
        fs::create_dir(dir.path().join(name)).unwrap();
        fs::write(dir.path().join(name).join("manifest.json"), manifest).unwrap();
    }
    fs::create_dir_all(dir.path().join("folder/manifest.json")).unwrap();
    assert!(find_in(dir.path()).is_empty());
    assert!(find_in(&dir.path().join("missing")).is_empty());
}

#[test]
fn an_unknown_size_is_zero() {
    let dir = temp();
    let manifest = written_manifest();
    let (start, _) = manifest.split_once(r#""totals""#).unwrap();
    fs::write(dir.path().join("manifest.json"), start).unwrap();
    let found = find_in(dir.path());
    assert_eq!((found.len(), found[0].size), (1, 0));
    assert!(found[0].machine.is_some());
}

/// Only the end of a large manifest is read for the size.
#[test]
fn a_large_manifest_has_its_size_at_the_end() {
    let dir = temp();
    let (start, end) = {
        let manifest = written_manifest();
        let (start, end) = manifest.split_once(r#""locked":[]"#).unwrap();
        (start.to_owned(), end.to_owned())
    };
    let filler = r#"{"totals":{"archive_bytes":7}},"#.repeat(10_000);
    let large = format!(r#"{start}"locked":[{filler}{{}}]{end}"#);
    fs::write(dir.path().join("manifest.json"), large).unwrap();
    assert_eq!(find_in(dir.path())[0].size, 4);
}

#[test]
fn links_are_not_followed() {
    let dir = temp();
    let outside = temp();
    put_folder(&outside.path().join("SaveKeeper-A"));
    put_zip(&outside.path().join("SaveKeeper-B.zip"));
    let (backups, root) = (dir.path().join("Backups"), dir.path());
    fs::create_dir(&backups).unwrap();
    link_folder(&root.join("all"), outside.path());
    link_folder(
        &backups.join("SaveKeeper-A"),
        &outside.path().join("SaveKeeper-A"),
    );
    assert_eq!(fs::read_dir(root.join("all")).unwrap().count(), 2);
    assert!(find_in(root).is_empty());
}

/// A junction needs no rights, unlike a symbolic link.
#[cfg(windows)]
fn link_folder(link: &Path, target: &Path) {
    let mut mklink = std::process::Command::new("cmd");
    mklink
        .args(["/d", "/c", "mklink", "/j"])
        .args([link, target]);
    assert!(mklink.output().unwrap().status.success());
}

#[cfg(not(windows))]
fn link_folder(link: &Path, target: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}
