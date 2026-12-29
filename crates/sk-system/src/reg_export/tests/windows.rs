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
    let ExportedBranch { file, is_whole } =
        export_registry(RegHive::Hkcu, MOUSE, &out_file, &CancellationToken::new())
            .await
            .unwrap();
    assert!(is_whole);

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

/// The runner of [`RegExport::system`] that counts its calls.
struct Counting(AtomicUsize);

#[async_trait::async_trait]
impl CmdRunner for Counting {
    async fn run(&self, cmd: Cmd, cancel: &CancellationToken) -> Result<CmdOutput, ExportError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        SystemCmdRunner.run(cmd, cancel).await
    }
}

/// Exports a test key with the real `reg.exe` and registry: the result, the text and the number
/// of runs of `reg.exe`.
async fn export_test_key(key: &sk_testkit::RegTestKey) -> (ExportedBranch, String, usize) {
    let dir = temp_dir();
    let out_file = dir.path().join("key.reg");
    let runner = Arc::new(Counting(AtomicUsize::new(0)));
    let export = RegExport {
        runner: runner.clone(),
        ..RegExport::system()
    };
    let cancel = CancellationToken::new();
    let branch = export
        .export(
            system_windir().as_deref(),
            RegHive::Hkcu,
            key.subkey(),
            &out_file,
            &cancel,
        )
        .await
        .unwrap();
    (branch, reg_text(&out_file), runner.0.load(Ordering::SeqCst))
}

/// `reg.exe` alone leaves out most of this.
#[tokio::test]
async fn long_names_and_everything_after_them_are_saved() {
    let key = sk_testkit::RegTestKey::new();
    let long_value = "v".repeat(300);
    let long_key = "k".repeat(255);
    for name in ["a", &long_value, "z1", "z2"] {
        key.key().set_value(name, &"data").unwrap();
    }
    for name in ["a", "a/b", &long_key, "z1", r"z1\deep", "z2"] {
        let (sub, _) = key.key().create_subkey(name).unwrap();
        sub.set_value("in", &1u32).unwrap();
    }
    let (branch, text, runs) = export_test_key(&key).await;
    assert!(branch.is_whole);
    assert_eq!(runs, 2);
    for name in ["a", &long_value, "z1", "z2"] {
        assert!(text.contains(&format!("\"{name}\"=\"data\"\r\n")), "{name}");
    }
    for name in ["a", "a/b", &long_key, "z1", r"z1\deep", "z2"] {
        let section = format!(
            "[HKEY_CURRENT_USER\\{}\\{name}]\r\n\"in\"=dword:00000001\r\n",
            key.subkey()
        );
        assert!(text.contains(&section), "{name}");
    }
}

/// Everything else is still written by `reg.exe`, in one run.
#[tokio::test]
async fn an_ordinary_branch_is_exported_by_reg_exe() {
    let key = sk_testkit::RegTestKey::new();
    key.key().set_value("", &"default").unwrap();
    key.key().set_value(r#"q"\=[x]"#, &r#"C:\"x""#).unwrap();
    key.key().set_value("v".repeat(255), &1u32).unwrap();
    // Lines that look like names.
    let lines = "one\r\n[HKEY_CURRENT_USER\\no]\r\n\"no\"=\"\\\r\n";
    key.key().set_value("lines", &lines).unwrap();
    key.set_raw_value("long", 3, &[7; 500]);
    key.set_raw_value("empty", 2, &[]);
    for name in ["Ключ é", r"a/b\c/d", "a]b", " x ", &"k".repeat(254)] {
        let (sub, _) = key.key().create_subkey(name).unwrap();
        sub.set_value("Имя", &"значение").unwrap();
    }
    let (branch, text, runs) = export_test_key(&key).await;
    assert!(branch.is_whole);
    assert_eq!(runs, 1);
    // The own serializer writes text with line breaks as numbers.
    assert!(text.contains("\"lines\"=\"one"), "{text}");
}

/// The comparison relies on it (`names::has_end`), whatever comes last.
#[tokio::test]
async fn reg_exe_ends_every_file_with_an_empty_line() {
    let ends: [Option<(u32, &[u8])>; 6] = [
        None,
        Some((1, b"a\0\0\0")),
        Some((1, b"a\0\r\0\n\0\0\0")),
        Some((4, &[1, 0, 0, 0])),
        Some((3, &[7; 100])),
        Some((2, &[])),
    ];
    for value in ends {
        let key = sk_testkit::RegTestKey::new();
        if let Some((kind, data)) = value {
            key.set_raw_value("last", kind, data);
        }
        let (branch, text, runs) = export_test_key(&key).await;
        assert!(branch.is_whole);
        assert_eq!(runs, 1, "{text}");
        assert!(text.ends_with("\r\n\r\n"), "{text}");
    }
}

/// Nobody can write this name into a `.reg` file.
#[tokio::test]
async fn a_name_with_a_line_break_is_reported() {
    let key = sk_testkit::RegTestKey::new();
    key.key().set_value("a\nb", &1u32).unwrap();
    key.key().set_value("c", &1u32).unwrap();
    let (branch, text, _) = export_test_key(&key).await;
    assert!(!branch.is_whole);
    assert!(text.contains("\"c\"=dword:00000001"), "{text}");
}

/// How long the comparison takes next to `reg.exe` itself.
#[tokio::test]
#[ignore = "a measurement: creates 20,000 test keys"]
async fn large_branch_is_compared_fast() {
    let key = sk_testkit::RegTestKey::new();
    for n in 0..20_000 {
        let name = format!(r"group {}\key {n}", n / 200);
        let (sub, _) = key.key().create_subkey(name).unwrap();
        for value in 0..5 {
            let data = "data of a value ".repeat(10);
            sub.set_value(format!("value {value}"), &data).unwrap();
        }
    }
    let dir = temp_dir();
    let out_file = dir.path().join("large.reg");
    let export = RegExport::system();
    let cancel = CancellationToken::new();
    let windir = system_windir().unwrap();
    let program = reg_exe(&windir);
    let branch = full_key(RegHive::Hkcu, key.subkey());
    let start = std::time::Instant::now();
    let run = export.run_reg_exe(program.to_str().unwrap(), &branch, &out_file, &cancel);
    assert!(matches!(run.await, Ok(Run::Done)));
    let reg_exe = start.elapsed();
    let keys = export.keys.as_ref();
    let start = std::time::Instant::now();
    let lost =
        crate::reg_export::complete::lost(keys, RegHive::Hkcu, key.subkey(), &out_file, &cancel)
            .unwrap();
    println!("reg.exe {reg_exe:?}, comparison {:?}", start.elapsed());
    assert_eq!(lost, 0);
}
