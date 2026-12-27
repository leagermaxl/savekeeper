//! Windows resources of a built program (SPEC-14 §4.2): the application manifest, extracted with
//! `mt.exe` of the Windows SDK, VERSIONINFO, as Windows shows it, and the icon (§4.11).
//!
//! The SDK is a part of the MSVC build tools that link our programs, so a missing `mt.exe` is an
//! error, never a skipped test.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use sk_core::version;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};
use winreg::RegKey;

/// Checks the manifest, VERSIONINFO and icon of `exe`, one of the SaveKeeper programs. `dpi_aware`: it
/// has windows. Panics on a difference.
pub fn assert_exe_resources(exe: &Path, description: &str, dpi_aware: bool) {
    let numbers = version::VERSION.split('-').next().unwrap_or_default();
    let numbers = format!("{numbers}.0");

    let manifest = exe_manifest(exe);
    for part in [
        format!(r#"name="SaveKeeper" version="{numbers}""#),
        r#"level="asInvoker" uiAccess="false""#.to_owned(),
        // Windows 10 and 11.
        r#"Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}""#.to_owned(),
        ">true</longPathAware>".to_owned(),
        ">UTF-8</activeCodePage>".to_owned(),
        r#"name="Microsoft.Windows.Common-Controls" version="6.0.0.0""#.to_owned(),
    ] {
        assert!(manifest.contains(&part), "no {part} in\n{manifest}");
    }
    assert_eq!(
        manifest.contains(">PerMonitorV2</dpiAwareness>"),
        dpi_aware,
        "{manifest}"
    );

    assert_icon(exe);

    let info = version_info(exe);
    let field = |name: &str| info.get(name).map(String::as_str).unwrap_or_default();
    let file_name = exe.file_name().unwrap_or_default().to_string_lossy();
    for (name, value) in [
        ("FileVersionRaw", &*numbers),
        ("ProductVersionRaw", &*numbers),
        ("ProductName", "SaveKeeper"),
        ("FileDescription", description),
        ("CompanyName", "Max Lyubchenko"),
        ("LegalCopyright", "Copyright (c) 2026 Max Lyubchenko"),
        ("OriginalFilename", &*file_name),
    ] {
        assert_eq!(field(name), value, "{name} in {info:?}");
    }
    // `version::with_date()`. The scripts that write the two texts do not always rerun together
    // (SPEC-14 §4.6), so `.dirty` and the date may differ in a development build.
    let commit = version::full().trim_end_matches(".dirty");
    for name in ["FileVersion", "ProductVersion"] {
        let rest = field(name).strip_prefix(commit).unwrap_or_default();
        let date = rest.strip_prefix(".dirty").unwrap_or(rest);
        let date = date.strip_prefix(" (").and_then(|d| d.strip_suffix(')'));
        assert!(
            date.is_some_and(|d| d.len() == version::BUILD_DATE.len()),
            "{name} is not {}: {info:?}",
            version::with_date()
        );
    }
}

/// Checks that `exe` has every layer of `icon.ico`. A resource compiler copies the images as
/// they are.
fn assert_icon(exe: &Path) {
    let read = |path: &Path| {
        std::fs::read(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
    };
    let ico =
        read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/icons/icon.ico"));
    let exe = read(exe);
    // Entries of 16 bytes after the header of 6; the length and the offset end an entry.
    for entry in ico[6..]
        .as_chunks::<16>()
        .0
        .iter()
        .take(usize::from(ico[4]))
    {
        let number = |at: usize| {
            let bytes = [entry[at], entry[at + 1], entry[at + 2], entry[at + 3]];
            u32::from_le_bytes(bytes) as usize
        };
        let image = &ico[number(12)..][..number(8)];
        // Resources are aligned to 4 bytes at least.
        let found = exe
            .windows(image.len())
            .step_by(4)
            .any(|part| part == image);
        assert!(found, "no icon layer of {} px", entry[0]);
    }
}

/// The application manifest embedded in `exe` (resource 1), extracted with `mt.exe`. Panics if
/// there is no manifest, it is not valid, or the Windows SDK has no `mt.exe`.
pub fn exe_manifest(exe: &Path) -> String {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("cannot create a folder: {e}"));
    let out = dir.path().join("exe.manifest");
    let mt = mt_exe();
    let mut extract = Command::new(&mt);
    extract
        .arg("-nologo")
        .arg(format!("-inputresource:{};#1", exe.display()))
        .arg(format!("-out:{}", out.display()));
    run(&mut extract);
    let mut validate = Command::new(&mt);
    validate
        .args(["-nologo", "-validate_manifest", "-manifest"])
        .arg(&out);
    run(&mut validate);
    std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("cannot read the manifest: {e}"))
}

/// `mt.exe` of the newest installed Windows SDK.
fn mt_exe() -> PathBuf {
    let bin = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows Kits\Installed Roots",
            KEY_READ | KEY_WOW64_32KEY,
        )
        .and_then(|key| key.get_value::<String, _>("KitsRoot10"))
        .map(|root| Path::new(&root).join("bin"))
        .unwrap_or_else(|e| panic!("mt.exe: no Windows 10/11 SDK: {e}"));
    let versions = std::fs::read_dir(&bin)
        .unwrap_or_else(|e| panic!("mt.exe: cannot read {}: {e}", bin.display()));
    versions
        .flatten()
        // An x64 program also runs on Windows 11 for ARM.
        .map(|version| version.path().join("x64").join("mt.exe"))
        .filter(|mt| mt.is_file())
        .max()
        .unwrap_or_else(|| panic!("no mt.exe in {}", bin.display()))
}

/// VERSIONINFO of `exe`: the texts, and the numbers as `FileVersionRaw` and `ProductVersionRaw`.
fn version_info(exe: &Path) -> BTreeMap<String, String> {
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
        $i = [Diagnostics.FileVersionInfo]::GetVersionInfo($env:SK_EXE); \
        'FileVersion','ProductVersion','ProductName','FileDescription','CompanyName',\
        'LegalCopyright','OriginalFilename' | ForEach-Object { \"$_=$($i.$_)\" }; \
        'File','Product' | ForEach-Object { $k = $_; $n = 'Major','Minor','Build','Private' | \
        ForEach-Object { $i.\"$k$_`Part\" }; \"${k}VersionRaw=$($n -join '.')\" }";
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| panic!("SystemRoot is not set"));
    let shell = Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut command = Command::new(shell);
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("SK_EXE", exe);
    run(&mut command)
        .lines()
        .filter_map(|line| line.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
        .collect()
}

/// Output of a program that must succeed.
fn run(command: &mut Command) -> String {
    let output = command
        .output()
        .unwrap_or_else(|e| panic!("cannot start {command:?}: {e}"));
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "{command:?}: {}\n{text}{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    text
}
