//! Backups that another program changed (zip-slip, SPEC-13 §5), and valid ones that look
//! unusual.

use super::*;

#[test]
fn paths_out_of_the_backup_are_refused() {
    let cases = [
        ("/entries/0/archive_path", format!("files/{ID}/../../x")),
        ("/entries/0/archive_path", format!(r"files/{ID}/..\..\x")),
        ("/entries/0/archive_path", format!("files/{ID}/C:/x")),
        ("/entries/0/archive_path", format!("files/{ID}")),
        ("/entries/0/archive_path", format!("files/{ID}0/x")),
        ("/entries/0/archive_path", "C:/Windows/x".to_owned()),
        ("/entries/0/archive_path", r"\\server\share\x".to_owned()),
        ("/entries/0/archive_path", "/x".to_owned()),
        ("/entries/0/original_name", "SL2/../../x".to_owned()),
        ("/entries/0/original_name", "SL2/./x".to_owned()),
        ("/entries/0/original_name", "SL2//x".to_owned()),
        ("/entries/0/original_name", r"..\x".to_owned()),
        ("/entries/0/original_name", "C:/x".to_owned()),
        ("/entries/0/original_name", "/x".to_owned()),
        ("/entries/0/finding_id", "..".to_owned()),
        ("/findings/0/id", "../x".to_owned()),
        ("/findings/0/archive_dir", "files/..".to_owned()),
        ("/findings/1/archive_path", "registry/../x.reg".to_owned()),
        ("/findings/1/archive_path", format!("files/{ID}/x")),
        ("/exports/0/finding_id", "a/b".to_owned()),
        ("/exports/0/files/0/archive_path", "system/../x".to_owned()),
        ("/exports/0/files/0/archive_path", "winget.json".to_owned()),
    ];
    for (place, bad) in cases {
        let mut manifest = manifest();
        *manifest.pointer_mut(place).unwrap() = json!(bad);
        untrusted_path(open_bytes(&backup(&manifest), None));
    }
    // The same in a folder.
    let dir = temp();
    let mut manifest = manifest();
    manifest["entries"][0]["archive_path"] = json!("../x");
    fs::write(dir.path().join("manifest.json"), manifest.to_string()).unwrap();
    assert_eq!(
        untrusted_path(open_path(dir.path().to_path_buf(), None)),
        "../x"
    );
}

#[test]
fn escaped_names_are_safe() {
    let mut manifest = manifest();
    for (escaped, original) in [
        ("CON~sk/a.~sk", "CON/a."),
        // Possible in NTFS.
        ("...~sk/ ~sk", ".../ "),
        (".. ~sk/x", ".. /x"),
    ] {
        let entry = &mut manifest["entries"][0];
        entry["archive_path"] = json!(format!("files/{ID}/{escaped}"));
        entry["original_name"] = json!(original);
        open_bytes(&backup(&manifest), None).unwrap();
    }
}

#[test]
fn only_a_link_can_be_the_folder_of_a_finding() {
    let mut manifest = manifest();
    let entry = &mut manifest["entries"][0];
    entry["archive_path"] = json!(format!("files/{ID}"));
    entry["kind"] = json!("symlink");
    open_bytes(&backup(&manifest), None).unwrap();
    for kind in ["file", "dir"] {
        manifest["entries"][0]["kind"] = json!(kind);
        untrusted_path(open_bytes(&backup(&manifest), None));
    }
}

/// Also files that the manifest does not have.
#[test]
fn zip_with_an_unsafe_name_is_refused() {
    let manifest = manifest().to_string();
    for name in [
        "../evil.exe",
        "files/../../evil.exe",
        r"..\evil.exe",
        "C:/evil.exe",
        "../dir/",
    ] {
        let bytes = zip_of(&[
            (name, b""),
            (SAVE, b"save"),
            ("manifest.json", manifest.as_bytes()),
        ]);
        // The library may write a name in another way.
        let zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let written: Vec<_> = zip.file_names_raw().map(<[u8]>::to_vec).collect();
        assert_eq!(written[0], name.as_bytes());
        assert_eq!(untrusted_path(open_bytes(&bytes, None)), name);
        let encrypted = open_bytes(&encrypt(&bytes), Some(PASSPHRASE));
        assert_eq!(untrusted_path(encrypted), name);
    }
}

#[cfg(windows)]
#[test]
fn links_in_a_folder_are_not_followed() {
    let dir = temp();
    let (outside, root) = (dir.path().join("outside"), dir.path().join("backup"));
    fs::create_dir_all(outside.join("SL2")).unwrap();
    fs::write(outside.join("SL2/ER0000.sl2"), "secret").unwrap();
    fs::create_dir_all(root.join("files")).unwrap();
    fs::write(root.join("manifest.json"), manifest().to_string()).unwrap();
    // A junction needs no rights, unlike a symbolic link.
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/j"])
        .arg(root.join("files").join(ID))
        .arg(&outside)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let opened = open_path(root, None).unwrap();
    assert_err!(read(&opened, SAVE), RestoreError::Damaged { .. });
}
