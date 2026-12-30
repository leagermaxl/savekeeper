//! Windows integration test of `SystemRegistry` (SPEC-02 §3.4, T-02-10, T-02-11).
//!
//! Only a temporary key `HKCU\Software\SaveKeeperTest\<uuid>`
//! (`sk_testkit::RegTestKey`, SPEC-12 §4.2) is written and read; no other
//! key of this machine is touched.
#![cfg(windows)]

use std::process::Command;

use sk_core::model::RegHive;
use sk_core::registry::{ExactKey, KeyState, RegData, RegValue, RegistryReader, SystemRegistry};
use sk_testkit::RegTestKey;

/// A test key with values of each type and two subkeys.
fn test_key() -> RegTestKey {
    let key = RegTestKey::new();
    key.key()
        .set_value("Name", &"value")
        .unwrap_or_else(|e| panic!("{e}"));
    key.key()
        .set_value("", &"default")
        .unwrap_or_else(|e| panic!("{e}"));
    key.key()
        .set_value("Count", &42u32)
        .unwrap_or_else(|e| panic!("{e}"));
    key.key()
        .set_value("Embedded", &"before\0after")
        .unwrap_or_else(|e| panic!("{e}"));
    key.key()
        .create_subkey("Beta")
        .unwrap_or_else(|e| panic!("{e}"));
    key.key()
        .create_subkey(r"alpha\Deep")
        .unwrap_or_else(|e| panic!("{e}"));
    // `winreg` cannot write REG_EXPAND_SZ through `set_value`; reg.exe can.
    let status = Command::new("reg")
        .args([
            "add",
            &key.path(),
            "/v",
            "Expand",
            "/t",
            "REG_EXPAND_SZ",
            "/d",
            r"%SystemRoot%\sk",
            "/f",
        ])
        .output()
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(status.status.success(), "reg add failed: {status:?}");
    key
}

#[test]
fn key_state_present_missing_and_root() {
    let key = test_key();
    let reg = SystemRegistry;
    assert_eq!(
        reg.key_state(RegHive::Hkcu, key.subkey()),
        KeyState::Present
    );
    let messy = format!("/{}//", key.subkey().replace('\\', "/").to_lowercase());
    assert_eq!(reg.key_state(RegHive::Hkcu, &messy), KeyState::Present);
    assert_eq!(
        reg.key_state(RegHive::Hkcu, &format!(r"{}\alpha\Deep", key.subkey())),
        KeyState::Present
    );
    assert_eq!(
        reg.key_state(RegHive::Hkcu, &format!(r"{}\NoSuchKey", key.subkey())),
        KeyState::Missing
    );
    assert_eq!(reg.key_state(RegHive::Hkcu, ""), KeyState::Present);
}

#[test]
fn string_value_reads_sz_and_expands_expand_sz() {
    let key = test_key();
    let reg = SystemRegistry;
    let sub = key.subkey();
    assert_eq!(
        reg.string_value(RegHive::Hkcu, sub, "Name"),
        Some("value".to_owned())
    );
    assert_eq!(
        reg.string_value(RegHive::Hkcu, sub, "name"),
        Some("value".to_owned())
    );
    assert_eq!(
        reg.string_value(RegHive::Hkcu, sub, ""),
        Some("default".to_owned())
    );
    // Up to the first NUL.
    assert_eq!(
        reg.string_value(RegHive::Hkcu, sub, "Embedded"),
        Some("before".to_owned())
    );
    let system_root = std::env::var("SystemRoot").unwrap();
    assert_eq!(
        reg.string_value(RegHive::Hkcu, sub, "Expand"),
        Some(format!(r"{system_root}\sk"))
    );
    // Another type, a missing value, a missing key.
    assert_eq!(reg.string_value(RegHive::Hkcu, sub, "Count"), None);
    assert_eq!(reg.string_value(RegHive::Hkcu, sub, "Missing"), None);
    let missing = format!(r"{sub}\NoSuchKey");
    assert_eq!(reg.string_value(RegHive::Hkcu, &missing, "Name"), None);
}

#[test]
fn dword_value_reads_only_dwords() {
    let key = test_key();
    let reg = SystemRegistry;
    let sub = key.subkey();
    assert_eq!(reg.dword_value(RegHive::Hkcu, sub, "Count"), Some(42));
    assert_eq!(reg.dword_value(RegHive::Hkcu, sub, "Name"), None);
    assert_eq!(reg.dword_value(RegHive::Hkcu, sub, "Expand"), None);
    assert_eq!(reg.dword_value(RegHive::Hkcu, sub, "Missing"), None);
    let missing = format!(r"{sub}\NoSuchKey");
    assert_eq!(reg.dword_value(RegHive::Hkcu, &missing, "Count"), None);
}

#[test]
fn subkeys_lists_direct_children() {
    let key = test_key();
    let reg = SystemRegistry;
    let mut names = reg.subkeys(RegHive::Hkcu, key.subkey());
    names.sort_by_key(|name| name.to_lowercase());
    assert_eq!(names, ["alpha", "Beta"]);
    assert_eq!(
        reg.subkeys(RegHive::Hkcu, &format!(r"{}\alpha", key.subkey())),
        ["Deep"]
    );
    assert!(reg
        .subkeys(RegHive::Hkcu, &format!(r"{}\Beta", key.subkey()))
        .is_empty());
    assert!(reg
        .subkeys(RegHive::Hkcu, &format!(r"{}\NoSuchKey", key.subkey()))
        .is_empty());
}

fn utf16le(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn values_lists_raw_values_of_each_type() {
    let key = RegTestKey::new();
    key.set_raw_value("", 1, &utf16le("default\0"));
    key.set_raw_value("Name", 1, &utf16le("Жук\0"));
    key.set_raw_value("Embedded", 1, &utf16le("before\0after\0"));
    key.set_raw_value("Expand", 2, &utf16le("%SystemRoot%\\sk\0"));
    key.set_raw_value("List", 7, &utf16le("a\0bc\0\0"));
    key.set_raw_value("Count", 4, &42u32.to_le_bytes());
    key.set_raw_value("Big", 11, &(1u64 << 40).to_le_bytes());
    key.set_raw_value("Bin", 3, &[0, 1, 0xFF]);
    key.set_raw_value("None", 0, &[7]);
    key.key()
        .create_subkey("Empty")
        .unwrap_or_else(|e| panic!("{e}"));

    let reg = SystemRegistry;
    let mut values = reg
        .values(RegHive::Hkcu, key.subkey())
        .unwrap_or_else(|| panic!("no values"));
    values.sort_by_key(|v| v.name.to_lowercase());
    let value = |name: &str, data: RegData| RegValue {
        name: name.to_owned(),
        data,
    };
    assert_eq!(
        values,
        [
            value("", RegData::String("default".to_owned())),
            value("Big", RegData::Qword(1 << 40)),
            value("Bin", RegData::Binary(vec![0, 1, 0xFF])),
            value("Count", RegData::Dword(42)),
            // Up to the first NUL.
            value("Embedded", RegData::String("before".to_owned())),
            // Not expanded.
            value(
                "Expand",
                RegData::ExpandString(r"%SystemRoot%\sk".to_owned())
            ),
            // The empty tail is dropped.
            value(
                "List",
                RegData::MultiString(vec!["a".to_owned(), "bc".to_owned()])
            ),
            value("Name", RegData::String("Жук".to_owned())),
            value(
                "None",
                RegData::Other {
                    kind: 0,
                    bytes: vec![7]
                }
            ),
        ]
    );
    // The same key written another way, a key without values, a missing key.
    let messy = format!("/{}//", key.subkey().replace('\\', "/").to_lowercase());
    assert_eq!(reg.values(RegHive::Hkcu, &messy).map(|v| v.len()), Some(9));
    assert_eq!(
        reg.values(RegHive::Hkcu, &format!(r"{}\Empty", key.subkey())),
        Some(Vec::new())
    );
    assert_eq!(
        reg.values(RegHive::Hkcu, &format!(r"{}\NoSuchKey", key.subkey())),
        None
    );
}

#[test]
fn exact_keys_have_no_other_spelling_and_lose_nothing() -> std::io::Result<()> {
    let key = RegTestKey::new();
    let long = "n".repeat(300);
    let large = vec![7; 100_000];
    key.set_raw_value(&long, 3, &large);
    key.set_raw_value("Nul", 1, b"a\0\0\0b\0c");
    key.set_raw_value("", 0, &[]);
    key.key().create_subkey("a/b")?.0.set_value("in", &1u32)?;
    key.key().create_subkey("c")?.0.create_subkey("d")?;
    let open = |path: &str| ExactKey::open(RegHive::Hkcu, path);
    let root = open(key.subkey())?.expect("the key is there");
    assert_eq!(root.value(&long)?, Some((3, large)));
    assert_eq!(root.value("NUL")?, Some((1, b"a\0\0\0b\0c".to_vec())));
    assert_eq!(root.value("")?, Some((0, vec![])));
    assert_eq!(root.value("none")?, None);
    let below = |name: &str| open(&format!(r"{}\{name}", key.subkey()));
    let slash = below("a/b")?.expect("the key is there");
    assert_eq!(slash.value("in")?, Some((4, vec![1, 0, 0, 0])));
    assert!(below(r"a\b")?.is_none());
    assert!(below("c/d")?.is_none());
    assert!(below(r"none\d")?.is_none());
    Ok(())
}

#[test]
fn exact_keys_list_everything_as_it_is_stored() -> std::io::Result<()> {
    let key = RegTestKey::new();
    let units = |text: &str| -> Vec<u16> { text.encode_utf16().collect() };
    let bytes =
        |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let long = "n".repeat(300);
    let large = vec![7; 100_001];
    let mut expected = vec![
        (String::new(), RegData::String("default".to_owned())),
        ("a/b".to_owned(), RegData::Dword(1)),
        ("large".to_owned(), RegData::Binary(large.clone())),
        (long.clone(), RegData::ExpandString("%A%".to_owned())),
    ];
    key.set_raw_value("", 1, &bytes("default\0"));
    key.set_raw_value("a/b", 4, &1u32.to_le_bytes());
    key.set_raw_value("large", 3, &large);
    key.set_raw_value(&long, 2, &bytes("%A%\0"));
    // What the texts of `RegData` would lose stays in the bytes.
    for (name, kind, data) in [
        ("inner NUL", 1, bytes("a\0b\0")),
        ("no NUL", 1, bytes("ab")),
        ("odd", 1, vec![b'a', 0, 7]),
        ("empty", 2, vec![]),
        ("tail", 7, bytes("a\0\0\0")),
    ] {
        // `RegSetValueExW` also stores a NUL that happens to be behind a text without one.
        let guarded = [&data[..], &[7, 7]].concat();
        key.set_raw_value(name, kind, &guarded[..data.len()]);
        expected.push((name.to_owned(), RegData::Other { kind, bytes: data }));
    }
    let long_key = "k".repeat(255);
    key.key().create_subkey("c/d")?.0.set_value("in", &1u32)?;
    key.key().create_subkey(&long_key)?;

    let open = |path: &str| ExactKey::open_to_list(RegHive::Hkcu, &units(path));
    let root = open(key.subkey())?.expect("the key is there");
    let mut values = root.values()?;
    assert_eq!(
        root.value_names()?,
        values
            .iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>()
    );
    values.sort_by(|a, b| a.0.cmp(&b.0));
    let mut expected: Vec<_> = expected
        .iter()
        .map(|(n, d)| (units(n), d.clone()))
        .collect();
    expected.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(values, expected);
    let mut listed = SystemRegistry
        .exact_values(RegHive::Hkcu, &key.subkey().replace('\\', "/"))?
        .expect("the key is there");
    listed.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(listed, expected);
    let missing = format!(r"{}\missing", key.subkey());
    assert!(SystemRegistry
        .exact_values(RegHive::Hkcu, &missing)?
        .is_none());
    let mut subkeys = root.subkeys()?;
    subkeys.sort();
    assert_eq!(subkeys, [units("c/d"), units(&long_key)]);

    let below = |name: &str| open(&format!(r"{}\{name}", key.subkey()));
    let slash = below("c/d")?.expect("the key is there");
    assert_eq!(slash.value_names()?, [units("in")]);
    assert!(below(r"c\d")?.is_none());
    // A NUL would end the path: another key.
    assert!(below("c/d\0x").is_err());
    Ok(())
}
