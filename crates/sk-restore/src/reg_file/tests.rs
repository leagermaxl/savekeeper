#![allow(clippy::unwrap_used)]

use super::*;

pub(crate) const KEY: &str = r"Software\SaveKeeperTest\Game";
const HEADER: &str = "Windows Registry Editor Version 5.00\r\n\r\n";

pub(crate) const SCOPE: Scope<'static> = Scope {
    key: KEY,
    recursive: true,
};

pub(crate) fn utf16(text: &str) -> Vec<u8> {
    let units = std::iter::once(0xFEFF).chain(text.encode_utf16());
    units.flat_map(u16::to_le_bytes).collect()
}

/// A file with the values `lines` in the key of the tests.
pub(crate) fn file(lines: &str) -> Vec<u8> {
    utf16(&format!(
        "{HEADER}[HKEY_CURRENT_USER\\{KEY}]\r\n{lines}\r\n\r\n"
    ))
}

pub(crate) fn parsed(lines: &str) -> RegFile {
    RegFile::parse(&file(lines), SCOPE).unwrap()
}

fn text(file: &RegFile) -> String {
    let bytes = file.to_bytes().unwrap();
    let units: Vec<u16> = bytes[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    String::from_utf16(&units).unwrap()
}

impl RegFile {
    /// What an import of `other` does; at most `limit` values are set.
    pub(crate) fn import(&mut self, other: &Self, limit: usize) {
        let mut left = limit;
        for (path, key) in &other.keys {
            let own = self.keys.entry(path.clone()).or_insert_with(|| Key {
                path: key.path.clone(),
                values: BTreeMap::new(),
            });
            for (name, value) in key.values.iter().take(left) {
                own.values.insert(name.clone(), value.clone());
            }
            left = left.saturating_sub(key.values.len());
        }
    }

    /// Only the keys and values of `like`.
    pub(crate) fn only(&self, like: &Self) -> Self {
        let mut own = self.clone();
        own.keys.retain(|path, key| {
            let like = like.keys.get(path);
            key.values
                .retain(|name, _| like.is_some_and(|key| key.values.contains_key(name)));
            like.is_some()
        });
        own
    }

    pub(crate) fn without(mut self, name: &str) -> Self {
        for key in self.keys.values_mut() {
            key.values.remove(&fold(name));
        }
        self
    }

    /// All values are links.
    pub(crate) fn with_links(mut self) -> Self {
        for value in self
            .keys
            .values_mut()
            .flat_map(|key| key.values.values_mut())
        {
            value.kind = REG_LINK;
        }
        self
    }
}

/// The text is what `reg.exe` really writes: each LF gets a CR.
#[test]
fn exports_are_understood() {
    let hex = vec!["ab"; 60].join(",");
    let long = format!("{},\\\r\n  {}", &hex[..74], &hex[75..]);
    let lines = [
        r#"@="default \"quoted\" C:\\path""#,
        "\"lines\"=\"one\r\r\ntwo\r\n[HKEY_LOCAL_MACHINE\\\\X]\r\nq\\\"\"",
        "\"two\r\nlines\"=dword:0000000a",
        "\"Привет ✓ =;\t\"=\"мир\"",
        r#""empty"="""#,
        r#""none"=hex(0):"#,
        r#""binary"=hex:"#,
        r#""expand"=hex(2):25,00,41,00,25,00,00,00"#,
        r#""odd number"=hex(4):01,02,03"#,
        &format!("\"long\"=hex(b):{long}"),
        "\r\n[HKEY_CURRENT_USER\\software\\savekeepertest\\GAME\\a]b]",
        "\r\n[HKEY_CURRENT_USER\\software\\savekeepertest\\GAME\\ [x; y ]",
        r#""A"=dword:00000001"#,
    ];
    let file = parsed(&lines.join("\r\n"));
    let get = |key: &str, name: &str| {
        let value = file.value(&fold(key), &fold(name)).unwrap();
        (value.kind, value.data.clone())
    };
    let sz = |text: &str| (1, utf16(&format!("{text}\0"))[2..].to_vec());
    assert_eq!(get(KEY, ""), sz(r#"default "quoted" C:\path"#));
    let expected = sz("one\r\ntwo\n[HKEY_LOCAL_MACHINE\\X]\nq\"");
    assert_eq!(get(KEY, "lines"), expected);
    assert_eq!(get(KEY, "two\nlines"), (4, vec![10, 0, 0, 0]));
    assert_eq!(get(KEY, "привет ✓ =;\t"), sz("мир"));
    assert_eq!(get(KEY, "empty"), sz(""));
    assert_eq!(get(KEY, "none"), (0, vec![]));
    assert_eq!(get(KEY, "binary"), (3, vec![]));
    assert_eq!(get(KEY, "expand"), (2, utf16("%A%\0")[2..].to_vec()));
    assert_eq!(get(KEY, "odd number"), (4, vec![1, 2, 3]));
    assert_eq!(get(KEY, "long"), (11, vec![0xAB; 60]));
    let sub = format!(r"{KEY}\ [x; y ");
    assert_eq!(get(&sub, "a"), (4, vec![1, 0, 0, 0]));
    let mut paths: Vec<_> = file.paths().collect();
    paths.sort_unstable();
    // The key has the name that was checked.
    assert_eq!(paths, [KEY, &sub, &format!(r"{KEY}\a]b")]);
    // A name with a line break cannot be imported.
    assert_eq!(file.to_bytes(), None);
}

/// Data of the backup is never text in the file for `reg.exe`.
#[test]
fn a_new_file_has_the_same_values_and_no_text() {
    let file = parsed(
        "@=\"a\r\n[-HKEY_LOCAL_MACHINE\\\\X]\r\n[HKEY_CURRENT_USER\\\\Y]\"\r\n\
         \"[HKEY_LOCAL_MACHINE\\\\Z]\"=\"-\"\r\n\"n\"=dword:01020304",
    );
    let text = text(&file);
    let sections: Vec<_> = text.lines().filter(|line| line.starts_with('[')).collect();
    assert_eq!(sections, [format!("[HKEY_CURRENT_USER\\{KEY}]")]);
    let data = text.lines().skip(3).filter(|line| !line.is_empty());
    for line in data {
        let is_value = line.starts_with(['@', '"']) && line.contains("=hex(");
        assert!(is_value || line.starts_with("  "), "{line}");
    }
    let again = RegFile::parse(&file.to_bytes().unwrap(), SCOPE).unwrap();
    assert_eq!(again, file);
}

pub(crate) const HOSTILE: [(&str, Option<BlockReason>); 26] = {
    const FOREIGN: Option<BlockReason> = Some(BlockReason::ForeignHive);
    [
        ("\r\n[HKEY_LOCAL_MACHINE\\Software\\X]", FOREIGN),
        ("\r\n[HKEY_CLASSES_ROOT\\x]", FOREIGN),
        ("\r\n[HKEY_USERS\\S-1-5-18\\X]", FOREIGN),
        ("\r\n[HKLM\\Software\\X]", FOREIGN),
        ("\r\n[hkey_local_machine\\X]", FOREIGN),
        ("\r\n[HKCU\\Software\\SaveKeeperTest\\Game]", None),
        ("\r\n[HKEY_CURRENT_USER]", None),
        ("\r\n[HKEY_CURRENT_USER\\Software\\Other]", None),
        (
            "\r\n[HKEY_CURRENT_USER\\Software\\SaveKeeperTest\\Game2]",
            None,
        ),
        (
            "\r\n[HKEY_CURRENT_USER\\Software\\SaveKeeperTest\\Game\\\\x]",
            None,
        ),
        (
            "\r\n[HKEY_CURRENT_USER\\Software\\SaveKeeperTest\\Game\\]",
            None,
        ),
        (
            "\r\n[HKEY_CURRENT_USER\\Software\\SaveKeeperTest\\Game]",
            None,
        ),
        (
            "\r\n[-HKEY_CURRENT_USER\\Software\\SaveKeeperTest\\Game\\x]",
            None,
        ),
        ("\r\n[ HKEY_LOCAL_MACHINE\\X]", None),
        ("\r\n [HKEY_LOCAL_MACHINE\\X]", None),
        (
            "\r\n[HKEY_CURRENT_USER\\Software\\SaveKeeperTest\\Game\\x] ",
            None,
        ),
        ("\"a\"=-", None),
        ("\"a\"=\"b\" ; comment", None),
        ("; comment", None),
        ("\"a\" =\"b\"", None),
        ("\"a\"=\"b\\n\"", None),
        ("\"a\"=\"b", None),
        ("\"a\"=dword:1", None),
        ("\"a\"=hex:01,\\\r\n[HKEY_LOCAL_MACHINE\\X]", None),
        ("\"a\"=hex:1", None),
        ("\"a\"=\"b\"\r\n\"A\"=\"c\"", None),
    ]
};

#[test]
fn anything_else_is_refused() {
    for (lines, reason) in HOSTILE {
        let result = RegFile::parse(&file(lines), SCOPE);
        match reason {
            Some(reason) => assert_eq!(result, Err(Unusable::Blocked(reason)), "{lines}"),
            None => assert!(matches!(result, Err(Unusable::Invalid(_))), "{lines}"),
        }
    }
}

#[test]
fn other_kinds_of_files_are_refused() {
    let key = format!("[HKEY_CURRENT_USER\\{KEY}]\r\n");
    let good = format!("{HEADER}{key}");
    assert!(RegFile::parse(&utf16(&good), SCOPE).is_ok());
    let odd = [utf16(&good), vec![0]].concat();
    let big_endian = utf16(&good).chunks(2).flat_map(|b| [b[1], b[0]]).collect();
    let files: [Vec<u8>; 12] = [
        vec![],
        b"\xFF\xFE".to_vec(),
        good.clone().into_bytes(),
        utf16(&good)[2..].to_vec(),
        odd,
        big_endian,
        format!("REGEDIT4\r\n\r\n{key}").into_bytes(),
        utf16(&format!("REGEDIT4\r\n\r\n{key}")),
        utf16(HEADER),
        utf16(&good.replace("\r\n", "\n")),
        utf16(&format!("{HEADER}\"a\"=\"b\"\r\n{key}")),
        utf16(&format!("{good}\"a\0\"=\"b\"\r\n")),
    ];
    for (n, bytes) in files.iter().enumerate() {
        let result = RegFile::parse(bytes, SCOPE);
        assert!(matches!(result, Err(Unusable::Invalid(_))), "{n}");
    }
}

#[test]
fn a_damaged_file_does_not_panic() {
    let good = file("\"a\"=\"\\\\b\"\r\n\"c\"=hex(7):01,\\\r\n  02\r\n@=dword:00000001");
    for length in 0..good.len() {
        let _ = RegFile::parse(&good[..length], SCOPE);
        for byte in [0, b'"', b'\\', 0xD8, 0xFF] {
            let mut bytes = good.clone();
            bytes[length] = byte;
            let _ = RegFile::parse(&bytes, SCOPE);
        }
    }
}

/// A key that was saved without its subkeys has none in the file.
#[test]
fn the_scope_limits_the_keys() {
    let lines = format!("\r\n[HKEY_CURRENT_USER\\{KEY}\\sub]");
    assert!(RegFile::parse(&file(&lines), SCOPE).is_ok());
    let scope = Scope {
        recursive: false,
        ..SCOPE
    };
    assert!(RegFile::parse(&file(""), scope).is_ok());
    assert!(RegFile::parse(&file(&lines), scope).is_err());
    // Policies stay protected if a finding has a key above them.
    let above = r"Software\Microsoft\Windows\CurrentVersion";
    let bytes = utf16(&format!(
        "{HEADER}[HKEY_CURRENT_USER\\{above}\\policies\\x]\r\n"
    ));
    let scope = Scope {
        key: above,
        recursive: true,
    };
    let protected = Err(Unusable::Blocked(BlockReason::ProtectedLocation));
    assert_eq!(RegFile::parse(&bytes, scope), protected);
}

#[test]
fn some_keys_are_not_written() {
    let long = "x".repeat(256);
    let deep = vec!["x"; 513].join("\\");
    for (key, expected) in [
        (r"\Software//Game\", Ok(r"Software\Game".to_owned())),
        (r"Software\Policies2", Ok(r"Software\Policies2".to_owned())),
        ("", Err(BlockReason::ProtectedLocation)),
        (r"\/", Err(BlockReason::ProtectedLocation)),
        (r"SOFTWARE/policies\x", Err(BlockReason::ProtectedLocation)),
        (
            r"Software\Wow6432Node\Policies\x",
            Err(BlockReason::ProtectedLocation),
        ),
        (
            r"Software\Microsoft\Windows\CurrentVersion\Policies",
            Err(BlockReason::ProtectedLocation),
        ),
        ("Software\\a\r\nb", Err(BlockReason::InvalidPath)),
        (&long, Err(BlockReason::InvalidPath)),
        (&deep, Err(BlockReason::InvalidPath)),
    ] {
        assert_eq!(check_key(key), expected, "{key}");
    }
}

#[test]
fn keys_with_commands_are_known() {
    for (key, expected) in [
        (r"Software\Classes\vscode\shell\open\command", true),
        (r"software\microsoft\windows\currentversion\run", true),
        (r"Software\Microsoft\Windows\CurrentVersion\RunOnce", true),
        ("Environment", true),
        (
            r"Software\Wow6432Node\Microsoft\Windows\CurrentVersion\RunOnceEx\1",
            true,
        ),
        (r"Software\Microsoft\Office\16.0\Outlook\Addins\X", true),
        (r"Software\Microsoft\Office\Excel\Addins", true),
        (r"Software\Microsoft\Office test\Special\Perf", true),
        (r"Software\Microsoft\Office\16.0\Word\Options", false),
        (r"Software\Microsoft\Windows\CurrentVersion\Runner", false),
        (
            r"Software\Classes\VirtualStore\MACHINE\SOFTWARE\Game",
            false,
        ),
        (r"Software\7-Zip", false),
    ] {
        assert_eq!(starts_programs(key), expected, "{key}");
    }
}

#[test]
fn files_are_compared_by_value() {
    let old = parsed("\"a\"=\"1\"\r\n\"b\"=\"2\"");
    assert!(old.contains(&parsed("\"A\"=\"1\"")));
    // Text without its last NUL is exported with one.
    assert!(old.contains(&parsed("\"a\"=hex(1):31,00")));
    assert!(!old.contains(&parsed("\"a\"=hex(2):31,00,00,00")));
    assert!(!old.contains(&parsed("\"c\"=\"1\"")));
    assert!(!parsed("\"A\"=\"3\"").adds_to(&old));
    assert!(parsed("\"c\"=\"1\"").adds_to(&old));
    let sub = parsed(&format!("\r\n[HKEY_CURRENT_USER\\{KEY}\\sub]"));
    assert!(sub.adds_to(&old) && !old.contains(&sub));
}

#[test]
fn names_are_folded_like_in_windows() {
    for (one, other) in [("Ключ é", "КЛЮЧ É"), ("ᾀ", "ᾈ"), ("ǆ", "Ǆ"), ("ÿ", "Ÿ")]
    {
        assert_eq!(fold(one), fold(other), "{one}");
    }
    let different = [
        ("kapi", "kapı"),
        ("KAPI", "kapı"),
        ("ς", "σ"),
        ("ß", "ss"),
        ("ſ", "s"),
        ("µ", "μ"),
        ("\u{212A}", "k"),
        ("İ", "i"),
    ];
    for (one, other) in different {
        assert_ne!(fold(one), fold(other), "{one}");
    }
    let file = parsed("\"kapi\"=\"1\"\r\n\"kapı\"=\"2\"");
    assert_eq!(file.keys[&fold(KEY)].values.len(), 2);
}

/// Two names of the registry must never be one name there and two here.
#[cfg(windows)]
#[test]
fn windows_merges_no_names_that_are_two_here() {
    let key = sk_testkit::RegTestKey::new();
    let open = ExactKey::open(RegHive::Hkcu, key.subkey())
        .unwrap()
        .unwrap();
    let cased =
        ('\u{80}'..=char::MAX).filter(|c| !c.to_uppercase().eq([*c]) || !c.to_lowercase().eq([*c]));
    let mut count = 0;
    for c in cased {
        count += 1;
        let name = c.to_string();
        // The value has the first character that Windows takes for the same.
        match open.value(&name).unwrap() {
            None => key.set_raw_value(&name, 3, name.as_bytes()),
            Some((_, first)) => {
                let first = String::from_utf8(first).unwrap();
                assert_eq!(fold(&first), fold(&name), "{first} {name}");
            }
        }
    }
    assert!(count > 2000);
}

/// `a` was replaced, `new` was added, `same` did not change.
#[test]
fn an_undo_returns_only_what_the_restore_has_set() {
    let old = parsed("\"a\"=\"old\"\r\n\"same\"=\"s\"\r\n\"other\"=\"x\"");
    let restored = parsed("\"a\"=\"new\"\r\n\"same\"=\"s\"\r\n\"new\"=\"n\"");
    for (now, import, changed) in [
        // As restored; another value was changed, which is no matter of the restore.
        (
            "\"a\"=\"new\"\r\n\"same\"=\"s\"\r\n\"new\"=\"n\"\r\n\"other\"=\"y\"",
            Some("\"a\"=\"old\""),
            false,
        ),
        // Never imported, or undone already.
        ("\"a\"=\"old\"\r\n\"same\"=\"s\"", None, false),
        // Deleted since.
        (
            "\"new\"=\"n\"",
            Some("\"a\"=\"old\"\r\n\"same\"=\"s\""),
            false,
        ),
        // Changed since.
        ("\"a\"=\"mine\"\r\n\"same\"=\"s\"", None, true),
        (
            "\"a\"=\"new\"\r\n\"same\"=\"mine\"",
            Some("\"a\"=\"old\""),
            true,
        ),
        (
            "\"a\"=\"old\"\r\n\"same\"=\"s\"\r\n\"new\"=\"mine\"",
            None,
            true,
        ),
    ] {
        let undo = undo(&restored, &old, &parsed(now));
        assert_eq!(undo.import, import.map(parsed).unwrap_or_default(), "{now}");
        assert_eq!(undo.changed.len(), usize::from(changed), "{now}");
    }
}
