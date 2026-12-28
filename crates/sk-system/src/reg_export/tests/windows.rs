//! Real `reg.exe export` of existing `HKCU` keys: the registry is only read.

use super::*;

/// `.reg` text of an exported file: UTF-16LE after the BOM.
fn reg_text(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..2], [0xFF, 0xFE], "no UTF-16LE BOM");
    let (pairs, _) = bytes[2..].as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    String::from_utf16(&units).unwrap()
}

#[tokio::test]
async fn exports_control_panel_mouse() {
    let dir = temp_dir();
    let out_file = dir.path().join("mouse").join("control-panel-mouse.reg");
    let file = export_registry(RegHive::Hkcu, MOUSE, &out_file, &CancellationToken::new())
        .await
        .unwrap();

    assert_eq!(file.rel_path, PathBuf::from("control-panel-mouse.reg"));
    assert_eq!(file.bytes, std::fs::metadata(&out_file).unwrap().len());
    let bytes = std::fs::read(&out_file).unwrap();
    assert_eq!(file.blake3, blake3::hash(&bytes).to_hex().to_string());
    let text = reg_text(&out_file);
    assert!(
        text.starts_with("Windows Registry Editor Version 5.00"),
        "{text:.200}"
    );
    assert!(
        text.contains(r"[HKEY_CURRENT_USER\Control Panel\Mouse]"),
        "{text:.400}"
    );
}

/// With a shared `%TEMP%` some of these files had another key, or `reg.exe` failed.
#[tokio::test]
async fn exports_at_the_same_time_do_not_mix() {
    const KEYS: [&str; 4] = [
        MOUSE,
        r"Control Panel\Keyboard",
        r"Control Panel\International",
        "Environment",
    ];
    let dir = temp_dir();
    let mut tasks = tokio::task::JoinSet::new();
    for n in 0..64 {
        let key = KEYS[n % KEYS.len()];
        let out_file = dir.path().join(format!("{n}.reg"));
        tasks.spawn(async move {
            let cancel = CancellationToken::new();
            export_registry(RegHive::Hkcu, key, &out_file, &cancel)
                .await
                .unwrap();
            let text = reg_text(&out_file).to_lowercase();
            let wanted = format!(r"[hkey_current_user\{key}").to_lowercase();
            let mut keys = text.lines().filter(|line| line.starts_with('['));
            assert!(
                keys.next().unwrap().starts_with(&wanted),
                "{key}: {text:.300}"
            );
            assert!(keys.all(|line| line.starts_with(&wanted)), "{key}");
        });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap();
    }
}

#[tokio::test]
async fn missing_key_is_not_available() {
    let dir = temp_dir();
    let out_file = dir.path().join("missing.reg");
    let result = export_registry(
        RegHive::Hkcu,
        r"Software\SaveKeeperTest\NoSuchKey-2b9f0c4e",
        &out_file,
        &CancellationToken::new(),
    )
    .await;
    assert!(
        matches!(result, Err(ExportError::NotAvailable)),
        "{result:?}"
    );
    assert!(!out_file.exists());
}
