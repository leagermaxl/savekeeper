#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::{Cursor, Write};
use std::iter;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::container::Container;
use super::zip_end::{tests::zip64, Limits};
use super::*;

const ID: &str = "3fa2c9e01b7d44aa";
const SAVE: &str = "files/3fa2c9e01b7d44aa/SL2/ER0000.sl2";
const PASSPHRASE: &str = "correct horse";

/// A folder under `<workspace>/target/tmp`, removed on drop.
pub(crate) fn temp() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    // `mklink` needs a path without `..`.
    let base = std::path::absolute(base).unwrap();
    fs::create_dir_all(&base).unwrap();
    let mut builder = tempfile::Builder::new();
    builder.prefix("sk-open-").tempdir_in(base).unwrap()
}

/// A manifest with one saved file, one registry key and one export.
pub(crate) fn manifest() -> Value {
    let finding = |id: &str, target: Value| {
        json!({
            "id": id, "title": "x", "category": "game_save", "target": target,
            "sensitivity": "none", "status": "complete"
        })
    };
    let mut files = finding(
        ID,
        json!({ "kind": "file_set", "root": r"{APPDATA}\Game", "include": [], "exclude": [] }),
    );
    files["archive_dir"] = json!(format!("files/{ID}"));
    let mut registry = finding(
        "5c1e0a9d3b2f7e61",
        json!({ "kind": "registry", "hive": "hkcu", "key": "Software\\X", "recursive": true }),
    );
    registry["archive_path"] = json!("registry/5c1e0a9d3b2f7e61.reg");
    json!({
        "format": "savekeeper-backup",
        "schema_version": 1,
        "status": "complete",
        "backup_id": "7b1c1f4e-2d3a-4b5c-8d9e-0f1a2b3c4d5e",
        "scan_id": "7b1c1f4e-2d3a-4b5c-8d9e-0f1a2b3c4d5e",
        "app_version": "0.1.0",
        "created_at": "2026-09-28T14:30:12Z",
        "finished_at": "2026-09-28T14:41:57Z",
        "container": { "format": "zip", "encrypted": false, "compression_level": 6 },
        "environment": {
            "os": {
                "product": "Windows 11 Pro", "display_version": "24H2", "build": "26100.2033",
                "arch": "x86_64", "ui_language": "ru-RU"
            },
            "machine_name": "DESKTOP-01", "known_folders": {}, "drives": [], "launchers": [],
            "is_elevated": false
        },
        "findings": [files, registry],
        "entries": [{
            "finding_id": ID, "kind": "file", "source": r"{APPDATA}\Game\SL2\ER0000.sl2",
            "archive_path": SAVE, "original_name": null, "size": 4,
            "mtime": null, "ctime": null, "attributes": [], "blake3": null, "flags": []
        }],
        "exports": [{
            "finding_id": "e0c47a1f9b8d2233", "exporter_id": "winget", "params": {},
            "files": [{ "archive_path": "system/winget/winget.json", "size": 2, "blake3": "00" }],
            "status": "complete", "elevated": false
        }],
        "locked": [], "errors": [],
        "totals": { "files": 1, "bytes": 4, "archive_bytes": 4, "locked": 0, "errors": 0 },
        "verification": { "performed": true, "ok": true, "checked_files": 1, "mismatches": [] }
    })
}

pub(crate) fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(content).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// An archive with one saved file and this manifest.
fn backup_with(manifest: &[u8]) -> Vec<u8> {
    zip_of(&[(SAVE, b"save"), ("manifest.json", manifest)])
}

fn backup(manifest: &Value) -> Vec<u8> {
    backup_with(manifest.to_string().as_bytes())
}

/// Fast to open: 4 rounds of the key derivation.
pub(crate) fn encrypt(plain: &[u8]) -> Vec<u8> {
    let mut recipient = age::scrypt::Recipient::new(PASSPHRASE.into());
    recipient.set_work_factor(2);
    let encryptor = age::Encryptor::with_recipients(iter::once(&recipient as _)).unwrap();
    let mut writer = encryptor.wrap_output(Vec::new()).unwrap();
    writer.write_all(plain).unwrap();
    writer.finish().unwrap()
}

fn open_path(path: PathBuf, passphrase: Option<&str>) -> Result<OpenedBackup, RestoreError> {
    open(BackupSource {
        path,
        passphrase: passphrase.map(Into::into),
    })
}

/// Opens a file with this content and checks that it is not changed.
fn open_bytes(bytes: &[u8], passphrase: Option<&str>) -> Result<OpenedBackup, RestoreError> {
    let dir = temp();
    let path = dir.path().join("backup");
    fs::write(&path, bytes).unwrap();
    let opened = open_path(path.clone(), passphrase);
    if let Ok(backup) = &opened {
        assert_eq!(read(backup, SAVE).unwrap(), b"save");
        assert_eq!(read(backup, SAVE).unwrap(), b"save", "again");
    }
    assert!(fs::read(&path).unwrap() == bytes);
    opened
}

fn read(backup: &OpenedBackup, archive_path: &str) -> Result<Vec<u8>, RestoreError> {
    backup.read_file(archive_path, |content| {
        let mut bytes = Vec::new();
        content.read_to_end(&mut bytes).unwrap();
        bytes
    })
}

fn untrusted_path(result: Result<OpenedBackup, RestoreError>) -> String {
    match result {
        Err(RestoreError::Untrusted { archive_path }) => archive_path,
        other => panic!("{other:?}"),
    }
}

macro_rules! assert_err {
    ($result:expr, $pattern:pat) => {
        let result = $result;
        assert!(matches!(result, Err($pattern)), "{result:?}");
    };
}

#[test]
fn opens_a_zip() {
    let opened = open_bytes(&backup(&manifest()), None).unwrap();
    assert_eq!(
        serde_json::to_value(&opened.manifest).unwrap()["entries"][0]["size"],
        4
    );
    // A passphrase does no harm.
    open_bytes(&backup(&manifest()), Some("not used")).unwrap();
}

#[test]
fn opens_a_folder() {
    let dir = temp();
    let save = dir.path().join(SAVE);
    fs::create_dir_all(save.parent().unwrap()).unwrap();
    fs::write(save, "save").unwrap();
    fs::write(dir.path().join("manifest.json"), manifest().to_string()).unwrap();
    let opened = open_path(dir.path().to_path_buf(), None).unwrap();
    assert_eq!(read(&opened, SAVE).unwrap(), b"save");
    for missing in ["files/other", "files", "manifest.json/x"] {
        assert_err!(
            read(&opened, missing),
            RestoreError::MissingInArchive { .. }
        );
    }
}

#[test]
fn opens_an_encrypted_zip() {
    // Several chunks of the encryption: the archive is read from its end.
    let noise: Vec<u8> = (0..300_000u32)
        .flat_map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect();
    let manifest = manifest().to_string();
    let plain = zip_of(&[
        ("logs/first", &noise),
        (SAVE, b"save"),
        ("logs/last", &noise),
        ("manifest.json", manifest.as_bytes()),
    ]);
    let encrypted = encrypt(&plain);
    let opened = open_bytes(&encrypted, Some(PASSPHRASE));
    assert_eq!(opened.unwrap().manifest.entries.len(), 1);
    assert_err!(
        open_bytes(&encrypted, None),
        RestoreError::PassphraseRequired
    );
    let wrong = open_bytes(&encrypted, Some("another one"));
    assert!(!format!("{wrong:?}").contains("another one"));
    assert_err!(wrong, RestoreError::BadPassphrase);
}

#[test]
fn keeps_the_file_open_for_streams() {
    let dir = temp();
    let path = dir.path().join("a.zip.age");
    let manifest = manifest().to_string();
    let big = vec![7; 200_000];
    let plain = zip_of(&[
        ("logs/big", &big),
        (SAVE, b"save"),
        ("manifest.json", manifest.as_bytes()),
    ]);
    fs::write(&path, encrypt(&plain)).unwrap();
    let opened = open_path(path, Some(PASSPHRASE)).unwrap();
    // Half a file, then another one.
    let head = opened.read_file("logs/big", |content| {
        let mut head = [0; 10];
        content.read_exact(&mut head).map(|()| head)
    });
    assert_eq!(head.unwrap().unwrap(), [7; 10]);
    assert_eq!(read(&opened, SAVE).unwrap(), b"save");
    assert_eq!(read(&opened, "logs/big").unwrap(), big);
    assert_err!(
        read(&opened, "files/x"),
        RestoreError::MissingInArchive { .. }
    );
    assert_err!(read(&opened, "files/../x"), RestoreError::Untrusted { .. });
}

#[test]
fn damaged_encryption_is_an_error() {
    let encrypted = encrypt(&backup(&manifest()));
    for length in [30, 100, encrypted.len() - 1] {
        let cut = open_bytes(&encrypted[..length], Some(PASSPHRASE));
        assert_err!(cut, RestoreError::Damaged { .. });
    }
    let mut changed = encrypted.clone();
    *changed.last_mut().unwrap() ^= 1;
    assert_err!(
        open_bytes(&changed, Some(PASSPHRASE)),
        RestoreError::Damaged { .. }
    );
    // More memory than `age -d` would take.
    let header = String::from_utf8_lossy(&encrypted[..100]).into_owned();
    let at = header.find(" 2\n").unwrap();
    let mut slow = encrypted[..at].to_vec();
    slow.extend_from_slice(b" 23\n");
    slow.extend_from_slice(&encrypted[at + 3..]);
    assert_err!(
        open_bytes(&slow, Some(PASSPHRASE)),
        RestoreError::Damaged { .. }
    );
}

#[test]
fn other_files_are_no_backups() {
    let not_ours = json!({ "manifest_version": 3, "name": "browser extension" });
    let mut other_format = manifest();
    other_format["format"] = json!("other-backup");
    for bytes in [
        &b""[..],
        b"text",
        &zip_of(&[]),
        &zip_of(&[("a.txt", b"a")]),
        &backup(&not_ours),
        &backup(&json!([])),
        &backup(&json!({ "format": [[0], {}], "schema_version": 1 })),
        &backup(&json!({ "format": { "a": [1] }, "schema_version": 1 })),
        &backup(&other_format),
        &backup(&json!({ "format": 5 })),
    ] {
        assert_err!(open_bytes(bytes, None), RestoreError::NotABackup { .. });
        let encrypted = open_bytes(&encrypt(bytes), Some(PASSPHRASE));
        assert_err!(encrypted, RestoreError::NotABackup { .. });
    }
    let dir = temp();
    let empty = dir.path().to_path_buf();
    assert_err!(open_path(empty, None), RestoreError::NotABackup { .. });
    let missing = dir.path().join("missing.zip");
    assert_err!(open_path(missing, None), RestoreError::Io { .. });
}

/// With and without encryption: the program would end if the memory for these files was
/// reserved.
#[test]
fn a_forged_number_of_files_is_not_believed() {
    let good = backup(&manifest());
    let large = zip64(&good, |_| {});
    let forged = zip64(&good, |end| (end.files, end.bytes) = (1 << 40, 1 << 46));
    open_bytes(&large, None).unwrap();
    open_bytes(&encrypt(&large), Some(PASSPHRASE)).unwrap();
    assert_err!(open_bytes(&forged, None), RestoreError::Damaged { .. });
    let encrypted = open_bytes(&encrypt(&forged), Some(PASSPHRASE));
    assert_err!(encrypted, RestoreError::Damaged { .. });
}

#[test]
fn damaged_backups_are_errors() {
    let good = backup(&manifest());
    assert_err!(
        open_bytes(&good[..good.len() - 30], None),
        RestoreError::Damaged { .. }
    );
    let text = manifest().to_string();
    for bytes in [
        &b""[..],
        b"{",
        b"5",
        b"\xff",
        &text.as_bytes()[..text.len() / 2],
    ] {
        assert_err!(
            open_bytes(&backup_with(bytes), None),
            RestoreError::Damaged { .. }
        );
    }
    let nested = format!(r#"{{"format": {}"#, "[".repeat(100_000));
    let nested = backup_with(nested.as_bytes());
    assert_err!(open_bytes(&nested, None), RestoreError::Damaged { .. });
    let mut incomplete = manifest();
    incomplete.as_object_mut().unwrap().remove("entries");
    assert_err!(
        open_bytes(&backup(&incomplete), None),
        RestoreError::Damaged { .. }
    );
}

/// Whatever byte is wrong, opening ends with a result. In memory: there are many of them.
#[test]
fn flipped_bytes_do_not_panic() {
    let good = backup(&manifest());
    let limits = Limits {
        files: 100,
        bytes: 1 << 20,
    };
    for at in 0..good.len() {
        let mut bad = good.clone();
        bad[at] ^= 0xff;
        let Ok(container) = Container::open_zip(Box::new(Cursor::new(bad)), limits) else {
            continue;
        };
        let _ = container.check_names();
        let _ = manifest::read(&container).map(|manifest| paths::check_manifest(&manifest));
        let _ = container.read(SAVE, |content| content.read_to_end(&mut Vec::new()).is_ok());
    }
}

#[test]
fn only_known_versions_are_opened() {
    // A newer version may have any other fields.
    let mut newer = manifest();
    newer["schema_version"] = json!(2);
    let unknown = json!({ "format": "savekeeper-backup", "schema_version": 2, "files": [] });
    for manifest in [newer, unknown] {
        let result = open_bytes(&backup(&manifest), None);
        assert_err!(
            result,
            RestoreError::NewerSchema {
                found: 2,
                supported: 1
            }
        );
    }
    for version in [
        json!(0),
        json!(-1),
        json!(1.5),
        json!("1"),
        json!([1, [2]]),
        json!({ "a": {} }),
        Value::Null,
    ] {
        let mut manifest = manifest();
        manifest["schema_version"] = version;
        assert_err!(
            open_bytes(&backup(&manifest), None),
            RestoreError::Damaged { .. }
        );
    }
}

#[test]
fn unfinished_backups_are_opened() {
    for status in ["complete_with_issues", "incomplete", "verify_failed"] {
        let mut manifest = manifest();
        manifest["status"] = json!(status);
        open_bytes(&backup(&manifest), None).unwrap();
    }
}

#[test]
fn passphrase_is_not_shown() {
    let source = BackupSource {
        path: PathBuf::from("a.zip.age"),
        passphrase: Some(PASSPHRASE.into()),
    };
    let shown = format!("{source:?} {source:#?}");
    assert!(
        shown.contains("a.zip.age") && !shown.contains(PASSPHRASE),
        "{shown}"
    );
}

#[test]
fn an_open_backup_can_be_shared_between_threads() {
    fn check<T: Send + Sync>() {}
    check::<OpenedBackup>();
}

mod untrusted;
