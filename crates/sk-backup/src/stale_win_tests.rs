//! Windows tests of `remove_stale_partial` (T-10-16): junctions and symbolic links, files
//! that other programs hold, forms of paths.

#![allow(clippy::unwrap_used)]

use std::os::windows::fs::{symlink_dir, symlink_file, OpenOptionsExt};
use std::process::Command;

use sk_core::fs::set_attributes;

use super::tests::{assert_refused, temp_dir, tree, write};
use super::*;
use crate::session::remove_readonly;

/// A junction needs no administrator rights, unlike a symbolic link.
fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap()
        .status;
    assert!(status.success());
}

/// Whether the link was created: without administrator rights or the developer mode Windows
/// refuses it.
fn is_permitted(created: io::Result<()>) -> bool {
    const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;
    match created {
        Ok(()) => true,
        Err(e) if e.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD) => {
            println!("skipped: symbolic links are not permitted");
            false
        }
        Err(e) => panic!("{e}"),
    }
}

/// Opens `path` as a program that lets others only read it.
fn hold_open(path: &Path) -> File {
    let mut options = fs::OpenOptions::new();
    options.read(true).share_mode(1).open(path).unwrap()
}

#[track_caller]
fn assert_in_use(path: &Path, left: &[&Path]) {
    match remove_stale_partial(path) {
        Err(BackupError::Cleanup {
            paths,
            source,
            cause: None,
        }) => {
            assert_eq!(paths, left);
            assert_eq!(source.raw_os_error(), Some(32), "{source}");
        }
        result => panic!("{result:?}"),
    }
}

#[test]
fn links_are_refused() {
    let dir = temp_dir();
    let outside = dir.path().join("outside");
    let file = write(outside.join("a.zip.partial"));
    write(outside.join(JOURNAL));
    let mut links = vec![
        dir.path().join("junction.partial"),
        dir.path().join("junction.tmp.partial"),
        dir.path().join("junction.zip.partial"),
    ];
    for link in &links {
        junction(link, &outside);
    }
    let link = dir.path().join("link.zip.partial");
    if is_permitted(symlink_file(&file, &link)) {
        links.push(link);
        links.push(dir.path().join("link.partial"));
        symlink_dir(&outside, &links[links.len() - 1]).unwrap();
    }
    assert_eq!(stale_partials(dir.path()), []);
    for link in &links {
        assert_refused(link, dir.path());
        assert!(fs::symlink_metadata(link).is_ok());
    }
    // A link at the top level, also with a name of ours: not a folder of ours.
    for (name, link) in [
        ("b.partial", "files"),
        ("c.partial", "photos"),
        ("d.tmp.partial", "exports"),
    ] {
        let folder = dir.path().join(name);
        write(folder.join(JOURNAL));
        junction(&folder.join(link), &outside);
        assert_refused(&folder, dir.path());
    }
    let folder = dir.path().join("e.tmp.partial");
    fs::create_dir(&folder).unwrap();
    junction(&folder.join("exports"), &outside);
    assert_refused(&folder, dir.path());
    assert_eq!(stale_partials(dir.path()), []);
}

#[test]
fn links_in_a_folder_are_removed_without_their_targets() {
    let dir = temp_dir();
    let outside = dir.path().join("outside");
    let file = write(outside.join("sub").join("precious.txt"));
    set_attributes(&file, 0x1).unwrap();
    let before = tree(&outside);
    let folder = dir.path().join("b.partial");
    write(folder.join(JOURNAL));
    let files = folder.join("files");
    write(files.join("1").join("x"));
    junction(&files.join("junction"), &outside);
    junction(&files.join("1").join("junction"), &outside);
    junction(&files.join("broken"), &dir.path().join("missing"));
    if is_permitted(symlink_file(&file, files.join("file"))) {
        symlink_dir(&outside, files.join("folder")).unwrap();
        symlink_file(&file, files.join("1").join("file")).unwrap();
    }
    remove_stale_partial(&folder).unwrap();
    assert!(!folder.exists());
    assert_eq!(tree(&outside), before);
    assert_eq!(fs::read_to_string(&file).unwrap(), "content");
    assert!(fs::metadata(&file).unwrap().permissions().readonly());
}

#[test]
fn archive_or_journal_in_use_stays() {
    let dir = temp_dir();
    let zip = write(dir.path().join("a.zip.partial"));
    let journal = write(dir.path().join("a.zip.partial.entries.jsonl"));
    for held in [&zip, &journal] {
        let held = hold_open(held);
        assert_in_use(&zip, &[&zip, &journal]);
        // The archive leads to the journal: neither goes alone.
        assert!(zip.exists() && journal.exists());
        drop(held);
    }
    remove_stale_partial(&zip).unwrap();
    assert_eq!(tree(dir.path()).len(), 0);
}

/// A failure half way is an error, and the rest can still be removed.
#[test]
fn folder_removed_in_part_is_an_error_and_can_be_repeated() {
    let dir = temp_dir();
    let folder = dir.path().join("b.partial");
    for marker in [MANIFEST, JOURNAL] {
        let gone = write(folder.join("README.txt"));
        let held = write(folder.join("files").join("1").join("x"));
        let marker = write(folder.join(marker));
        fs::write(&marker, r#"{"format":"savekeeper-backup","v":1}"#).unwrap();
        let open = hold_open(&held);
        assert_in_use(&folder, &[&folder]);
        assert!(!gone.exists() && held.exists() && marker.exists());
        assert_eq!(stale_partials(dir.path()).len(), 1);
        drop(open);
        remove_stale_partial(&folder).unwrap();
        assert!(!folder.exists());
    }
}

/// Whatever cannot be removed, the other keys must go.
#[test]
fn one_file_in_use_does_not_save_the_others() {
    let dir = temp_dir();
    let outside = write(dir.path().join("outside").join("precious.txt"));
    let folder = dir.path().join("b.tmp.partial");
    let wifi = folder.join("exports").join("wifi");
    for path in ["A.xml", "B.xml", "deep/1/D.xml"] {
        write(wifi.join(path));
    }
    junction(&wifi.join("deep").join("link"), outside.parent().unwrap());
    let others = [
        folder.join("0123456789abcdef.reg"),
        folder.join("exports-2").join("x.xml"),
        folder.join("fedcba9876543210.reg"),
    ];
    for path in &others {
        write(path.clone());
    }
    let locked = wifi.join("deep").join("1").join("D.xml");
    let open = hold_open(&locked);
    assert_in_use(&folder, &[&folder]);
    // In `exports` the removal may stop at any file, the other entries are gone.
    assert!(locked.exists() && outside.exists());
    let left = fs::read_dir(&folder).unwrap().map(|e| e.unwrap().path());
    assert_eq!(left.collect::<Vec<_>>(), [folder.join("exports")]);
    let listed = stale_partials(dir.path());
    let listed: Vec<_> = listed.iter().map(|stale| &stale.path).collect();
    assert_eq!(listed, [&folder]);
    drop(open);
    remove_stale_partial(&folder).unwrap();
    assert!(!folder.exists() && outside.exists());
}

/// Of the attributes only "read-only" is in the way.
#[test]
fn only_the_read_only_attribute_is_cleared() {
    use std::os::windows::fs::MetadataExt;
    const READONLY_HIDDEN: u32 = 0x1 | 0x2;

    let dir = temp_dir();
    let file = write(dir.path().join("x"));
    set_attributes(&file, READONLY_HIDDEN).unwrap();
    let attributes = || fs::metadata(&file).unwrap().file_attributes();
    let seen = std::cell::RefCell::new(Vec::new());
    let denied = |_: &Path| {
        seen.borrow_mut().push(attributes());
        Err(io::Error::from_raw_os_error(5))
    };
    remove_readonly(&file, denied).unwrap_err();
    assert_eq!(*seen.borrow(), [READONLY_HIDDEN, 0x2]);
    assert_eq!(attributes(), READONLY_HIDDEN);
}

/// A hard link shares its attributes with the other file, which is not ours.
#[test]
fn file_that_stays_keeps_its_attributes() {
    let dir = temp_dir();
    let outside = write(dir.path().join("precious.txt"));
    set_attributes(&outside, 0x1).unwrap();
    let is_readonly = || fs::metadata(&outside).unwrap().permissions().readonly();
    let folder = dir.path().join("b.partial");
    write(folder.join(JOURNAL));
    let link = folder.join("files").join("1").join("link");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    fs::hard_link(&outside, &link).unwrap();
    // Windows checks this for every name of a file on its own.
    let open = hold_open(&link);
    assert_in_use(&folder, &[&folder]);
    assert!(is_readonly() && link.exists());
    drop(open);
    // The attribute is cleared after "access denied", but it comes back if that was no help.
    let denied = |_: &Path| Err(io::Error::from_raw_os_error(5));
    remove_readonly(&link, denied).unwrap_err();
    assert!(is_readonly());

    remove_stale_partial(&folder).unwrap();
    assert_eq!(fs::read_to_string(&outside).unwrap(), "content");
}

#[test]
fn forms_of_windows_paths() {
    let dir = temp_dir();
    let zip = write(dir.path().join("a.zip.partial"));
    let plain = write(dir.path().join("plain.txt"));
    // A stream of a file that is not ours.
    let mut stream = plain.clone().into_os_string();
    stream.push(":x.zip.partial");
    let stream = PathBuf::from(stream);
    fs::write(&stream, "stream").unwrap();
    assert_refused(&stream, dir.path());
    assert_eq!(fs::read_to_string(&stream).unwrap(), "stream");

    let text = zip.to_str().unwrap();
    let (drive, rest) = text.split_at(2);
    for odd in [
        format!(r"\\.\{text}"),
        format!(r"\\?\GLOBALROOT\{text}"),
        rest.to_owned(),
        format!("{drive}a.zip.partial"),
        format!("{}?.zip.partial", &text[..text.len() - 13]),
        format!(r"{drive}\"),
        r"\\localhost\a.zip.partial".to_owned(),
    ] {
        assert_refused(Path::new(&odd), dir.path());
    }
    // Another spelling of the same absolute path is fine.
    for same in [text.replace('\\', "/"), format!(r"\\?\{text}")] {
        write(zip.clone());
        remove_stale_partial(Path::new(&same)).unwrap();
        assert!(!zip.exists());
    }
}
