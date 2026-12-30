//! Registry phase with the real `reg.exe` and registry (SPEC-10 §6). Writes
//! only temporary keys under `HKCU\Software\SaveKeeperTest`
//! (`sk_testkit::RegTestKey`, removed on drop).

#![allow(clippy::unwrap_used)]

use std::slice::from_ref;

use sk_core::registry::SystemRegistry;
use sk_testkit::RegTestKey;

use super::test_util::{finding, reg_text, World};
use super::*;
use crate::FindingStatus;

fn sample_key() -> RegTestKey {
    let key = RegTestKey::new();
    let utf16 = |s: &str| -> Vec<u8> { s.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    key.set_raw_value("", 1, &utf16("default \"q\" C:\\x\0"));
    key.set_raw_value("текст", 1, &utf16("Привет\0"));
    key.set_raw_value("expand", 2, &utf16("%USERPROFILE%\\a\0"));
    key.set_raw_value("binary", 3, &(0..=99).collect::<Vec<u8>>());
    key.set_raw_value("dword", 4, &7u32.to_le_bytes());
    key.set_raw_value("multi", 7, &utf16("a\0b\0\0"));
    key.set_raw_value("qword", 11, &7u64.to_le_bytes());
    key.set_raw_value("none", 0, &[1, 2]);
    key
}

#[tokio::test]
async fn reg_exe_exports_the_test_key_with_subkeys() {
    let key = sample_key();
    let (sub, _) = key.key().create_subkey("Sub").unwrap();
    sub.set_value("inner", &"v").unwrap();
    let world = World::new();
    let app = finding(key.subkey(), true);

    let out = world.run(&SystemRegistry, &RegExe, from_ref(&app)).await;
    out.result.unwrap();
    assert!(out.state.errors.is_empty(), "{:?}", out.state.errors);
    assert_eq!(
        out.state.findings[&app.id].status(),
        FindingStatus::Complete
    );
    let bytes = world.saved(&app);
    assert_eq!(
        out.state.registry[&app.id].blake3,
        blake3::hash(&bytes).to_hex().as_str()
    );
    let text = reg_text(&bytes);
    assert!(text.starts_with("Windows Registry Editor Version 5.00\r\n"));
    let section = format!(r"[HKEY_CURRENT_USER\{}\Sub]", key.subkey());
    assert!(text.contains(&section), "{text}");
    assert!(text.contains(r#""inner"="v""#), "{text}");
    assert_eq!(world.temp_files(), 0);
}

/// For a key without subkeys both ways must give the same file.
#[tokio::test]
async fn values_match_reg_exe_byte_for_byte() {
    let key = sample_key();
    // One key has one finding id: two backups.
    let mut saved = Vec::new();
    for recursive in [true, false] {
        let world = World::new();
        let app = finding(key.subkey(), recursive);
        let out = world.run(&SystemRegistry, &RegExe, from_ref(&app)).await;
        out.result.unwrap();
        assert!(out.state.errors.is_empty(), "{:?}", out.state.errors);
        saved.push(world.saved(&app));
    }
    assert_eq!(saved[0], saved[1]);
}

/// `reg.exe` leaves out the long names; nobody can write the one with a line break (SPEC-06
/// T-06-18).
#[tokio::test]
async fn long_names_are_saved_and_impossible_ones_are_reported() {
    let key = RegTestKey::new();
    let long = "v".repeat(300);
    key.key().set_value(&long, &1u32).unwrap();
    for (is_whole, status) in [
        (true, FindingStatus::Complete),
        (false, FindingStatus::Partial),
    ] {
        if !is_whole {
            key.key().set_value("line\nbreak", &1u32).unwrap();
        }
        let world = World::new();
        let app = finding(key.subkey(), true);
        let out = world.run(&SystemRegistry, &RegExe, from_ref(&app)).await;
        out.result.unwrap();
        assert!(reg_text(&world.saved(&app)).contains(&long));
        assert_eq!(out.state.findings[&app.id].status(), status);
        let codes: Vec<_> = out.state.errors.iter().map(|e| e.code).collect();
        let expected = [ErrorCode::Incomplete];
        assert_eq!(codes, expected[usize::from(is_whole)..]);
    }
}

/// The same for the values of one key; a text with a NUL inside keeps everything (SPEC-06
/// T-06-19).
#[tokio::test]
async fn values_are_saved_without_loss_and_impossible_names_are_reported() {
    let key = RegTestKey::new();
    let data: Vec<u8> = "a\0b\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    key.set_raw_value("inner", 1, &data);
    key.key().set_value("last", &1u32).unwrap();
    for (is_whole, status) in [
        (true, FindingStatus::Complete),
        (false, FindingStatus::Partial),
    ] {
        if !is_whole {
            key.key().set_value("line\nbreak", &1u32).unwrap();
            key.key().set_value("after", &2u32).unwrap();
        }
        let world = World::new();
        let app = finding(key.subkey(), false);
        let out = world.run(&SystemRegistry, &RegExe, from_ref(&app)).await;
        out.result.unwrap();
        let text = reg_text(&world.saved(&app));
        assert!(
            text.contains(r#""inner"=hex(1):61,00,00,00,62,00,00,00"#),
            "{text}"
        );
        assert!(text.contains(r#""last"=dword:00000001"#), "{text}");
        assert_eq!(text.contains(r#""after"=dword:00000002"#), !is_whole);
        assert!(!text.contains("break"), "{text}");
        assert_eq!(out.state.findings[&app.id].status(), status);
        let codes: Vec<_> = out.state.errors.iter().map(|e| e.code).collect();
        let expected = [ErrorCode::Incomplete];
        assert_eq!(codes, expected[usize::from(is_whole)..]);
    }
}

/// `.reg` cannot name the key itself, and a NUL must not lead to the key before it.
#[tokio::test]
async fn a_key_that_cannot_be_named_is_failed() {
    let key = RegTestKey::new();
    key.key().set_value("v", &1u32).unwrap();
    let (sub, _) = key.key().create_subkey("line\nbreak").unwrap();
    sub.set_value("v", &1u32).unwrap();
    for path in [
        format!("{}\\line\nbreak", key.subkey()),
        format!("{}\0rest", key.subkey()),
    ] {
        for recursive in [true, false] {
            let world = World::new();
            let app = finding(&path, recursive);
            let out = world.run(&SystemRegistry, &RegExe, from_ref(&app)).await;
            out.result.unwrap();
            assert!(out.state.registry.is_empty(), "{path:?}");
            assert_eq!(out.state.findings[&app.id].status(), FindingStatus::Failed);
            assert_eq!(out.state.errors[0].code, ErrorCode::Io);
            assert_eq!(world.temp_files(), 0);
        }
    }
}

#[tokio::test]
async fn missing_test_key_is_skipped() {
    // Created and removed again: the random name is not in use.
    let gone = {
        let key = RegTestKey::new();
        key.subkey().to_owned()
    };
    for recursive in [true, false] {
        let world = World::new();
        let app = finding(&gone, recursive);
        let out = world.run(&SystemRegistry, &RegExe, from_ref(&app)).await;
        out.result.unwrap();
        assert_eq!(out.state.findings[&app.id].status(), FindingStatus::Skipped);
        assert_eq!(out.state.errors[0].code, ErrorCode::NotFound);
        assert_eq!(world.temp_files(), 0);
    }
}

/// `HKLM\SECURITY` is readable by SYSTEM only; it is only opened, never written.
#[tokio::test]
async fn system_only_key_is_access_denied() {
    for recursive in [true, false] {
        let world = World::new();
        let mut security = finding("SECURITY", recursive);
        security.target = Target::Registry {
            hive: RegHive::Hklm,
            key: "SECURITY".to_owned(),
            recursive,
        };
        security.id = FindingId::for_target(&security.target);
        if SystemRegistry.key_state(RegHive::Hklm, "SECURITY") != KeyState::AccessDenied {
            return; // Runs as SYSTEM.
        }
        let out = world
            .run(&SystemRegistry, &RegExe, from_ref(&security))
            .await;
        out.result.unwrap();
        assert_eq!(out.state.errors[0].code, ErrorCode::AccessDenied);
        assert_eq!(
            out.state.findings[&security.id].status(),
            FindingStatus::Failed
        );
    }
}
