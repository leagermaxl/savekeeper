//! Windows tests of the removal: links, files that appear while it runs, "read-only".

#![allow(clippy::unwrap_used)]

use std::os::windows::fs::{symlink_file, OpenOptionsExt};
use std::process::Command;

use super::*;

/// Under `target/tmp`, like the other tests.
fn temp_dir() -> tempfile::TempDir {
    let base = std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"));
    let base = base.unwrap();
    fs::create_dir_all(&base).unwrap();
    let mut builder = tempfile::Builder::new();
    builder.prefix("sk-owned-").tempdir_in(base).unwrap()
}

fn write(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "content").unwrap();
}

/// Opens `path` as a program that lets others only read it.
fn hold_open(path: &Path) -> File {
    let mut options = OpenOptions::new();
    options.read(true).share_mode(1).open(path).unwrap()
}

/// Whether the junction was created.
fn junction(link: &Path, target: &Path) -> bool {
    Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap()
        .status
        .success()
}

/// Waiting for a file in use does not extend to files that were not there at the start.
#[test]
fn file_that_appears_during_the_removal_stays() {
    let dir = temp_dir();
    let folder = dir.path().join("b.partial");
    let [first, locked, new] = ["a", "b", "new"].map(|name| folder.join(name));
    write(&first);
    write(&locked);
    let open = hold_open(&locked);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while first.exists() {
                std::thread::yield_now();
            }
            // The folder has been listed, and `locked` is tried again until it is closed.
            fs::write(&new, "new").unwrap();
            drop(open);
        });
        remove(&folder, Kind::Folder).unwrap_err();
    });
    assert_eq!(fs::read_to_string(&new).unwrap(), "new");
}

#[test]
fn only_a_folder_itself_is_held() {
    let dir = temp_dir();
    let [folder, link] = ["folder", "link"].map(|name| dir.path().join(name));
    fs::create_dir(&folder).unwrap();
    assert!(junction(&link, &folder));
    let e = hold_folder(&link).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::NotADirectory);
    let held = hold_folder(&folder).unwrap();
    fs::remove_dir(&folder).unwrap_err();
    drop(held);
}

/// As if the held folder had been turned into a junction: its handle says so then.
#[test]
fn nothing_is_removed_through_a_folder_that_became_a_link() {
    let dir = temp_dir();
    let [folder, link] = ["b.tmp.partial", "link"].map(|name| dir.path().join(name));
    let files = ["exports/x.xml", "0123456789abcdef.reg", MARKERS[0]].map(|name| folder.join(name));
    files.iter().for_each(|path| write(path));
    assert!(junction(&link, &folder));
    let held = open_held(&link).unwrap();

    let check = || check_folder(&folder, Some(&held));
    let is_refused = |result: io::Result<()>| {
        assert_eq!(result.unwrap_err().kind(), ErrorKind::NotADirectory);
    };
    is_refused(check());
    is_refused(remove_contents(&folder, Some(&held)));
    for path in [&files[0], &files[1], &folder.join("exports")] {
        is_refused(remove_entry(path, &check));
    }
    assert!(files.iter().all(|path| path.exists()));

    // Between two attempts, too.
    let attempts = std::cell::Cell::new(0);
    let open = hold_open(&files[1]);
    is_refused(with_pauses(&[], || {
        attempts.set(attempts.get() + 1);
        let becomes_a_link = || if attempts.get() > 1 { check() } else { Ok(()) };
        remove_entry(&files[1], &becomes_a_link)
    }));
    drop(open);
    assert_eq!(attempts.get(), 2);

    // The link itself is no success either.
    is_refused(remove_empty(&folder, Some(held)));
    is_refused(remove_empty(&link, None));
    assert!(link.exists() && files.iter().all(|path| path.exists()));
}

#[test]
fn error_of_a_locked_link_is_its_own() {
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    let dir = temp_dir();
    let [file, link] = ["file", "link"].map(|name| dir.path().join(name));
    write(&file);
    if symlink_file(&file, &link).is_err() {
        println!("skipped: symbolic links are not permitted");
        return;
    }
    let mut options = OpenOptions::new();
    options.read(true).share_mode(1);
    let open = options
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&link);
    let open = open.unwrap();
    let e = remove_link(&link, &|| Ok(())).unwrap_err();
    assert_eq!(e.raw_os_error(), Some(32), "{e}");
    drop(open);
    remove_link(&link, &|| Ok(())).unwrap();
    assert!(file.exists());
}

/// NTFS removes read-only files by itself, so the pass is tested on its own.
#[test]
fn read_only_is_cleared_without_entering_links() {
    let dir = temp_dir();
    let outside = dir.path().join("outside").join("precious.txt");
    let folder = dir.path().join("files");
    let inside = folder.join("1").join("a.txt");
    let normal = folder.join("b.txt");
    for path in [&outside, &inside, &normal] {
        write(path);
    }
    let is_readonly = |path: &Path| fs::metadata(path).unwrap().permissions().readonly();
    for path in [&outside, &inside, &folder] {
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).unwrap();
    }
    assert!(junction(&folder.join("link"), outside.parent().unwrap()));

    let cleared = clear_readonly_below(&folder);
    assert!(!is_readonly(&folder) && !is_readonly(&inside) && is_readonly(&outside));
    assert_eq!(cleared.len(), 2);
    for (path, original) in cleared {
        restore_readonly(&path, original);
    }
    assert!(is_readonly(&folder) && is_readonly(&inside) && !is_readonly(&normal));

    // Files that stay keep it.
    let open = hold_open(&inside);
    remove_entry(&folder, &|| Ok(())).unwrap_err();
    assert!(is_readonly(&inside));
    drop(open);
    remove_entry(&folder, &|| Ok(())).unwrap();
    assert!(!folder.exists() && is_readonly(&outside));
    let meta = fs::metadata(&outside).unwrap();
    clear_readonly(&outside, &meta).unwrap();
}
