//! Tests of [`cloud_state`] (SPEC-02 §3.5, T-02-12) and [`set_attributes`]
//! (SPEC-02 §3.7) on the real file system.
//!
//! Files are created in a temporary folder under `<workspace>/target/tmp`,
//! not in the system temp folder; on Windows only attributes of these test
//! files are changed.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::*;
use crate::path::to_extended;

/// A fresh temporary folder under `<workspace>/target/tmp`.
fn temp_dir() -> TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("sk-core-cloud-")
        .tempdir_in(&base)
        .unwrap()
}

/// A folder below `root` whose path is longer than 260 characters.
fn long_dir(root: &Path) -> PathBuf {
    let mut dir = root.to_path_buf();
    while dir.as_os_str().len() <= 300 {
        dir.push("a-rather-long-folder-name-for-max-path");
    }
    fs::create_dir_all(to_extended(&dir)).unwrap();
    dir
}

/// Creates the file `name` in `dir` with a little content.
fn file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(to_extended(&path), b"save").unwrap();
    path
}

#[test]
fn missing_path_is_not_found() {
    let dir = temp_dir();
    let err = cloud_state(&dir.path().join("missing.sav")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
    let err = cloud_state(&dir.path().join("missing/inner.sav")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

#[test]
fn plain_file_and_folder_are_local() {
    let dir = temp_dir();
    let path = file(dir.path(), "plain.sav");
    assert_eq!(cloud_state(&path).unwrap(), CloudState::Local);
    assert_eq!(cloud_state(dir.path()).unwrap(), CloudState::Local);

    let deep = long_dir(dir.path());
    let path = file(&deep, "deep.sav");
    assert!(path.as_os_str().len() > 260);
    assert_eq!(cloud_state(&path).unwrap(), CloudState::Local);
    assert_eq!(cloud_state(&deep).unwrap(), CloudState::Local);
    let err = cloud_state(&deep.join("missing.sav")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

#[cfg(windows)]
mod win {
    use std::os::windows::fs::MetadataExt;

    use super::*;

    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;

    /// Marks `path` as offline and checks that `cloud_state` sees it without
    /// changing anything.
    fn assert_offline_is_cloud_only(path: &Path) {
        set_attributes(path, FILE_ATTRIBUTE_OFFLINE).unwrap();
        assert_eq!(cloud_state(path).unwrap(), CloudState::CloudOnly);
        let attrs = fs::metadata(to_extended(path)).unwrap().file_attributes();
        assert_ne!(attrs & FILE_ATTRIBUTE_OFFLINE, 0);
    }

    #[test]
    fn offline_file_is_cloud_only() {
        let dir = temp_dir();
        let path = file(dir.path(), "cloud.sav");
        assert_offline_is_cloud_only(&path);
        assert_eq!(fs::read(&path).unwrap(), b"save");
    }

    #[test]
    fn offline_file_with_long_path_is_cloud_only() {
        let dir = temp_dir();
        let deep = long_dir(dir.path());
        let path = file(&deep, "cloud.sav");
        assert!(path.as_os_str().len() > 260);
        assert_offline_is_cloud_only(&path);
        // The extended form of the same path gives the same answer.
        assert_eq!(
            cloud_state(&to_extended(&path)).unwrap(),
            CloudState::CloudOnly
        );
    }

    /// `set_attributes` sets exactly the given flags; 0 clears them (`NORMAL`).
    #[test]
    fn set_attributes_on_long_path() {
        const READONLY_HIDDEN_SYSTEM: u32 = 0x1 | 0x2 | 0x4;
        let dir = temp_dir();
        let path = file(&long_dir(dir.path()), "attrs.sav");
        set_attributes(&path, READONLY_HIDDEN_SYSTEM).unwrap();
        let attrs = crate::win::fs::attributes(&path).unwrap();
        assert_eq!(attrs & 0x27, READONLY_HIDDEN_SYSTEM);
        set_attributes(&path, 0).unwrap();
        let attrs = crate::win::fs::attributes(&path).unwrap();
        assert_eq!(attrs & 0x27, 0);
        let err = set_attributes(&dir.path().join("missing.sav"), 0).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn invalid_name_error_is_returned_as_is() {
        let dir = temp_dir();
        let err = cloud_state(&dir.path().join("a*b.sav")).unwrap_err();
        assert_ne!(err.kind(), ErrorKind::NotFound);
        assert!(err.raw_os_error().is_some());
    }
}

/// A finished backup never replaces another one (SPEC-10 FR-10-07).
#[test]
fn rename_new_refuses_an_existing_target() {
    let dir = temp_dir();
    let root = dir.path();
    let from = file(root, "new.partial");
    fs::write(&from, "new").unwrap();
    let taken = file(root, "taken.zip");
    fs::write(&taken, "old").unwrap();
    let folder = root.join("folder.partial");
    fs::create_dir(&folder).unwrap();
    // Even an empty folder is not replaced.
    let empty = root.join("empty");
    fs::create_dir(&empty).unwrap();
    for (from, to) in [
        (&from, &taken),
        (&from, &empty),
        (&folder, &empty),
        (&folder, &taken),
    ] {
        let err = rename_new(from, to).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists, "{from:?} {to:?}");
        assert!(from.exists());
    }
    assert_eq!(fs::read_to_string(&taken).unwrap(), "old");

    rename_new(&from, &root.join("free.zip")).unwrap();
    rename_new(&folder, &root.join("free")).unwrap();
    assert!(!from.exists() && !folder.exists());
    assert_eq!(fs::read_to_string(root.join("free.zip")).unwrap(), "new");
    assert!(root.join("free").is_dir());
    let missing = rename_new(&from, &root.join("other")).unwrap_err();
    assert_eq!(missing.kind(), ErrorKind::NotFound);
}

#[cfg(not(windows))]
#[test]
fn existing_path_is_local_outside_windows() {
    let dir = temp_dir();
    let path = file(dir.path(), "plain.sav");
    assert_eq!(cloud_state(&path).unwrap(), CloudState::Local);
}

/// Outside Windows only the read-only flag has an effect.
#[cfg(not(windows))]
#[test]
fn set_attributes_maps_readonly_outside_windows() {
    let dir = temp_dir();
    let path = file(dir.path(), "plain.sav");
    set_attributes(&path, 0x1 | 0x2).unwrap();
    assert!(fs::metadata(&path).unwrap().permissions().readonly());
    set_attributes(&path, 0).unwrap();
    assert!(!fs::metadata(&path).unwrap().permissions().readonly());
}

/// Opens a file or folder to delete it.
fn open_to_remove(path: &Path) -> fs::File {
    let mut options = fs::File::options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.access_mode(DELETE);
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    #[cfg(not(windows))]
    options.read(true);
    options.open(to_extended(path)).unwrap()
}

#[test]
fn an_open_file_or_empty_folder_is_removed() {
    let dir = temp_dir();
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    let path = file(&folder, "a.sav");
    let error = remove_open(&open_to_remove(&folder), &folder).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::DirectoryNotEmpty);
    // Another program reads it: the name is free all the same.
    let reader = fs::File::open(&path).unwrap();
    remove_open(&open_to_remove(&path), &path).unwrap();
    assert!(!path.exists());
    remove_open(&open_to_remove(&folder), &folder).unwrap();
    assert!(!folder.exists());
    drop(reader);
}

/// The open file goes away, not the one that has got its name.
#[cfg(windows)]
#[test]
fn a_file_is_removed_by_its_handle() {
    let dir = temp_dir();
    let path = file(dir.path(), "a.sav");
    let open = open_to_remove(&path);
    let moved = dir.path().join("b.sav");
    fs::rename(&path, &moved).unwrap();
    fs::write(&path, "new").unwrap();
    remove_open(&open, &path).unwrap();
    drop(open);
    assert!(!moved.exists());
    assert_eq!(fs::read(&path).unwrap(), b"new");

    let path = file(dir.path(), "read-only.sav");
    set_attributes(&path, 0x1).unwrap();
    let error = remove_open(&open_to_remove(&path), &path).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    set_attributes(&path, 0).unwrap();
}
