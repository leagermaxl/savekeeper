//! Leftovers of interrupted backups (SPEC-10 §4.6, §5, T-10-16): what is found, what is
//! removed and, above all, what is not. Everything is in temporary folders.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use sk_core::fs::set_attributes;
use tempfile::TempDir;

use super::*;

pub(super) fn temp_dir() -> TempDir {
    let base = std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"))
        .unwrap();
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("sk-stale-")
        .tempdir_in(base)
        .unwrap()
}

/// Writes a file with its folders.
pub(super) fn write(path: PathBuf) -> PathBuf {
    fs::create_dir_all(to_extended(path.parent().unwrap())).unwrap();
    fs::write(to_extended(&path), "content").unwrap();
    path
}

/// A manifest as a session begins and ends it.
fn own_manifest(folder: &Path) -> PathBuf {
    let path = write(folder.join(MANIFEST));
    fs::write(
        &path,
        r#"{"format":"savekeeper-backup","schema_version":1}"#,
    )
    .unwrap();
    path
}

/// Everything below `dir`.
pub(super) fn tree(dir: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(to_extended(dir)).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            found.extend(tree(&entry.path()));
        }
        found.insert(entry.path());
    }
    found
}

/// Asserts that `path` is refused and nothing below `dir` is deleted.
#[track_caller]
pub(super) fn assert_refused(path: &Path, dir: &Path) {
    let before = tree(dir);
    let result = remove_stale_partial(path);
    assert!(
        matches!(&result, Err(BackupError::NotStalePartial { path: p }) if p == path),
        "{path:?}: {result:?}"
    );
    assert_eq!(tree(dir), before, "{path:?}");
}

fn names(dir: &Path) -> Vec<String> {
    let names = fs::read_dir(dir).unwrap();
    let mut names: Vec<_> = names
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn found_with_time_and_size() {
    let dir = temp_dir();
    let zip = write(dir.path().join("a.zip.partial"));
    write(dir.path().join("b.partial").join(JOURNAL));
    let found = stale_partials(dir.path());
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].path, zip);
    assert_eq!(found[0].bytes, Some(7));
    let modified = fs::metadata(&zip).unwrap().modified().unwrap();
    assert_eq!(found[0].modified, Some(modified.into()));
    assert_eq!(found[1].path, dir.path().join("b.partial"));
    assert_eq!(found[1].bytes, None);
    assert!(found[1].modified.is_some());
}

/// Everything that is found can be removed, and only that.
#[test]
fn everything_found_is_removed_and_nothing_else() {
    let dir = temp_dir();
    let at = |name: &str| dir.path().join(name);
    write(at("a.zip.partial"));
    write(at("a.zip.partial.entries.jsonl"));
    write(at("B.ZIP.Partial"));
    write(at("c.zip.age.partial"));
    write(at("c.zip.partial"));
    write(at("d.partial").join("files").join("1").join("x"));
    write(at("d.partial").join("report.html"));
    write(at("d.partial").join("Desktop.ini"));
    write(at("d.partial").join(JOURNAL));
    own_manifest(&at("e.partial"));
    write(at("e.partial").join("logs").join("backup.log"));
    write(at("f.tmp-2.partial").join("exports-2").join("Wi-Fi.xml"));
    write(at("f.tmp-2.partial").join("3fa2c9e01b7d44aa.reg"));
    write(at("f.tmp-2.partial").join("3fa2c9e01b7d44aa-2.reg"));
    write(at("f.tmp-2.partial").join("Thumbs.db"));
    // A `dir` backup named `g.tmp`.
    write(at("g.tmp.partial").join("files").join("x"));
    write(at("g.tmp.partial").join(JOURNAL));
    let keep = [
        "a.README.txt",
        "a.zip",
        "aa.zip.partial.entries.jsonl",
        "c.zip.age",
        "c.zip.age.partial.entries.jsonl",
        "download.partial",
    ];
    for name in keep {
        write(at(name));
    }
    let found = stale_partials(dir.path());
    assert_eq!(found.len(), 8);
    for stale in found {
        remove_stale_partial(&stale.path).unwrap();
        assert!(!stale.path.exists());
        // It is gone now.
        assert_refused(&stale.path, dir.path());
    }
    assert_eq!(names(dir.path()), keep);
}

/// The plain and the encrypted archive are two leftovers: only the given one goes.
#[test]
fn plain_and_encrypted_archive_are_independent() {
    let dir = temp_dir();
    let plain = write(dir.path().join("a.zip.partial"));
    write(dir.path().join("a.zip.partial.entries.jsonl"));
    let encrypted = write(dir.path().join("a.zip.age.partial"));
    remove_stale_partial(&encrypted).unwrap();
    assert_eq!(
        names(dir.path()),
        ["a.zip.partial", "a.zip.partial.entries.jsonl"]
    );
    write(encrypted);
    remove_stale_partial(&plain).unwrap();
    assert_eq!(names(dir.path()), ["a.zip.age.partial"]);
}

#[test]
fn foreign_files_and_folders_are_refused() {
    let dir = temp_dir();
    let at = |name: &str| dir.path().join(name);
    write(at("download.partial"));
    write(at("a.zip"));
    write(at("a.zip.partial.bak"));
    write(at("a.zip.partial.entries.jsonl"));
    write(at("photos").join(JOURNAL));
    write(at("photos.partial").join("1.jpg"));
    // A name of ours with the wrong type.
    write(at("wrong.partial").join("files"));
    write(at("wrong.partial").join(JOURNAL));
    fs::create_dir_all(at("wrong2.partial").join(JOURNAL)).unwrap();
    fs::create_dir_all(at("wrong3.partial").join(MANIFEST)).unwrap();
    write(at("wrong4.tmp.partial").join("exports"));
    fs::create_dir_all(at("wrong5.tmp.partial").join("3fa2c9e01b7d44aa.reg")).unwrap();
    // A folder with the name of an archive, and a file with that of a folder.
    write(at("folder.zip.partial").join("x"));
    write(at("b.tmp.partial"));
    fs::create_dir(at("empty.tmp.partial")).unwrap();
    assert_eq!(stale_partials(dir.path()), []);
    for name in names(dir.path()) {
        assert_refused(&at(&name), dir.path());
    }
    assert_refused(&at("missing.zip.partial"), dir.path());
    assert_refused(dir.path(), dir.path());
}

/// Folders of other programs, or ours with something that is not: a user would lose it.
#[test]
fn folders_with_anything_foreign_are_refused() {
    let dir = temp_dir();
    let at = |name: &str| dir.path().join(name);
    for (folder, files) in [
        ("Album.partial", &["files/holiday.jpg", "thesis.docx"][..]),
        ("ext.partial", &["manifest.json", "src/main.js"]),
        ("ext2.partial", &["manifest.json"]),
        ("photos.tmp.partial", &["a/b.jpg"]),
        ("photos2.tmp.partial", &["exports/x", "b.jpg"]),
        ("photos3.tmp.partial", &["exportsX/x"]),
        ("photos4.tmp.partial", &["exports-x/x"]),
        ("reg.tmp.partial", &["settings.reg"]),
        ("reg2.tmp.partial", &["3fa2c9e01b7d44aa-.reg"]),
        ("reg3.tmp.partial", &["3fa2c9e01b7d44ag.reg"]),
        ("explorer.tmp.partial", &["desktop.ini"]),
        // Only a temporary folder has these.
        ("exports.partial", &["exports/x"]),
        (".partial", &["files/b.jpg"]),
        ("files.partial", &["files/x"]),
        ("system.partial", &["system/wifi/x.xml"]),
        (
            "all.partial",
            &[
                "files/x",
                "registry/x",
                "system/x",
                "logs/x",
                "report.html",
                "README.txt",
            ],
        ),
        ("mixed.partial", &["files/x", "entries.jsonl", "notes.txt"]),
        ("mixed2.partial", &["entries.jsonl", "photos/1.jpg"]),
    ] {
        for file in files {
            write(at(folder).join(file));
        }
    }
    fs::write(
        at("ext.partial").join(MANIFEST),
        r#"{"name":"browser ext"}"#,
    )
    .unwrap();
    // Not the whole manifest, or that of another program.
    for (i, content) in [
        "",
        r#"{"format":"savekeeper-backup""#,
        r#"{"format":"savekeeper-backup","schema_version":1,"entries":[{"#,
        r#"{"format":"savekeeper-backup-tool","v":1}"#,
        r#"{"name":"x","format":"savekeeper-backup"}"#,
    ]
    .iter()
    .enumerate()
    {
        let path = write(at(&format!("torn{i}.partial")).join(MANIFEST));
        fs::write(path, content).unwrap();
    }
    assert_eq!(stale_partials(dir.path()), []);
    for name in names(dir.path()) {
        assert_refused(&at(&name), dir.path());
    }
}

#[test]
fn odd_paths_are_refused() {
    let dir = temp_dir();
    let zip = write(dir.path().join("a.zip.partial"));
    let folder = dir.path().join("b.partial");
    write(folder.join(JOURNAL));
    fs::create_dir(dir.path().join("sub")).unwrap();
    // It exists relative to the working folder of the test, the root of the crate.
    let relative = Path::new("../../target/tmp")
        .join(dir.path().file_name().unwrap())
        .join("a.zip.partial");
    assert!(relative.exists());
    let text = |path: &Path| path.to_str().unwrap().to_owned();
    let base = text(dir.path());
    for path in [
        text(&relative),
        "a.zip.partial".to_owned(),
        String::new(),
        format!("{base}/sub/../a.zip.partial"),
        format!("{base}/./a.zip.partial"),
        format!("{base}/b.partial/"),
        format!("{base}/b.partial/."),
        format!("{base}/b.partial/files/.."),
    ] {
        assert_refused(Path::new(&path), dir.path());
    }
    remove_stale_partial(&zip).unwrap();
    remove_stale_partial(&folder).unwrap();
    assert_eq!(names(dir.path()), ["sub"]);
}

/// A folder with the name of the journal is not ours; the archive goes without it.
#[test]
fn foreign_companion_stays() {
    let dir = temp_dir();
    let zip = write(dir.path().join("a.zip.partial"));
    let inside = write(dir.path().join("a.zip.partial.entries.jsonl").join("x"));
    remove_stale_partial(&zip).unwrap();
    assert!(inside.exists() && !zip.exists());
}

#[test]
fn read_only_files_and_long_paths_are_removed() {
    let dir = temp_dir();
    let read_only = |path: &Path| set_attributes(path, 0x1).unwrap();
    let zip = write(dir.path().join("a.zip.partial"));
    let journal = write(dir.path().join("a.zip.partial.entries.jsonl"));
    let folder = dir.path().join("b.partial");
    let mut long = folder.join("files");
    for _ in 0..3 {
        long.push("x".repeat(100));
    }
    let long = write(long.join("save.dat"));
    let manifest = own_manifest(&folder);
    for path in [&zip, &journal, &long, &manifest] {
        read_only(path);
    }
    if cfg!(windows) {
        read_only(long.parent().unwrap());
        read_only(&folder);
    }
    remove_stale_partial(&zip).unwrap();
    remove_stale_partial(&folder).unwrap();
    assert_eq!(names(dir.path()), [""; 0]);
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;

    let dir = temp_dir();
    let outside = dir.path().join("outside");
    let file = write(outside.join("a.zip.partial"));
    write(outside.join(JOURNAL));
    symlink(&file, dir.path().join("link.zip.partial")).unwrap();
    symlink(&outside, dir.path().join("link.partial")).unwrap();
    assert_eq!(stale_partials(dir.path()), []);
    assert_refused(&dir.path().join("link.zip.partial"), dir.path());
    assert_refused(&dir.path().join("link.partial"), dir.path());

    let folder = dir.path().join("b.partial");
    write(folder.join(JOURNAL));
    let files = folder.join("files");
    write(files.join("1").join("x"));
    symlink(&outside, files.join("to-folder")).unwrap();
    symlink(&file, files.join("1").join("to-file")).unwrap();
    symlink(dir.path().join("missing"), files.join("broken")).unwrap();
    // At the top level a link makes the folder foreign, also with a name of ours.
    for (name, to) in [
        ("to-folder", &outside),
        ("README.txt", &file),
        ("logs", &outside),
    ] {
        let link = folder.join(name);
        symlink(to, &link).unwrap();
        assert_eq!(stale_partials(dir.path()), []);
        assert_refused(&folder, dir.path());
        fs::remove_file(link).unwrap();
    }
    remove_stale_partial(&folder).unwrap();
    assert!(!folder.exists() && file.exists() && outside.join(JOURNAL).exists());
}
