#[cfg(windows)]
mod windows;

mod complete;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use sk_core::registry::{MemRegistry, RegValue};

use super::*;
use crate::cmd::{CmdOutput, FakeCmdRunner};
use crate::exporters::test_util::{files_under, reg_file_content, reg_runner, temp_dir};

const MOUSE: &str = r"Control Panel\Mouse";

fn registry_with(keys: &[(RegHive, &str)]) -> Arc<MemRegistry> {
    let mut registry = MemRegistry::new();
    for (hive, key) in keys {
        registry.add_key(*hive, key);
    }
    Arc::new(registry)
}

fn reg_export(
    runner: FakeCmdRunner,
    registry: Arc<dyn RegistryReader>,
) -> (RegExport, Arc<FakeCmdRunner>) {
    let runner = Arc::new(runner);
    let export = RegExport::new(Arc::clone(&runner) as Arc<dyn CmdRunner>, registry);
    (export, runner)
}

/// A key that exists at the first check and is gone afterwards.
#[derive(Default)]
struct VanishingKey(AtomicUsize);

impl RegistryReader for VanishingKey {
    fn key_state(&self, _hive: RegHive, _key: &str) -> KeyState {
        match self.0.fetch_add(1, Ordering::SeqCst) {
            0 => KeyState::Present,
            _ => KeyState::Missing,
        }
    }
    fn string_value(&self, _hive: RegHive, _key: &str, _name: &str) -> Option<String> {
        None
    }
    fn dword_value(&self, _hive: RegHive, _key: &str, _name: &str) -> Option<u32> {
        None
    }
    fn subkeys(&self, _hive: RegHive, _key: &str) -> Vec<String> {
        Vec::new()
    }
    fn values(&self, _hive: RegHive, _key: &str) -> Option<Vec<RegValue>> {
        None
    }
}

fn failing_runner(code: i32, stdout: &str, stderr: &str) -> FakeCmdRunner {
    let (stdout, stderr) = (stdout.to_owned(), stderr.to_owned());
    FakeCmdRunner::new().on(REG_EXE, move |_| {
        Ok(CmdOutput {
            code,
            stdout: stdout.clone(),
            stderr: stderr.clone(),
            truncated: false,
        })
    })
}

#[test]
fn full_key_names_hive_and_normalized_key() {
    assert_eq!(full_key(RegHive::Hkcu, MOUSE), r"HKCU\Control Panel\Mouse");
    assert_eq!(
        full_key(RegHive::Hklm, r"\SOFTWARE//Foo\"),
        r"HKLM\SOFTWARE\Foo"
    );
    assert_eq!(full_key(RegHive::Hkcu, ""), "HKCU");
}

#[test]
fn reg_file_names_are_slugs_with_collision_suffixes() {
    let mut taken = BTreeSet::new();
    assert_eq!(reg_file_name(MOUSE, &mut taken), "control-panel-mouse.reg");
    assert_eq!(
        reg_file_name(r"Software\Microsoft\Windows\CurrentVersion\Run", &mut taken),
        "software-microsoft-windows-currentversion-run.reg"
    );
    assert_eq!(
        reg_file_name(r"Control Panel/Mouse", &mut taken),
        "control-panel-mouse-2.reg"
    );
    assert_eq!(
        reg_file_name(r"\control panel\mouse\", &mut taken),
        "control-panel-mouse-3.reg"
    );
    assert_eq!(
        reg_file_name(r"Software\7-Zip (x64)", &mut taken),
        "software-7-zip-x64.reg"
    );
    assert_eq!(
        reg_file_name(r"Software\Программа", &mut taken),
        "software-программа.reg"
    );
    assert_eq!(reg_file_name("", &mut taken), "key.reg");
    assert_eq!(reg_file_name(r"\ ", &mut taken), "key-2.reg");
}

#[tokio::test]
async fn exports_key_with_reg_exe_from_windows_folder() {
    let dir = temp_dir();
    let windir = dir.path().join("Windows");
    let out_file = dir.path().join("backup").join("mouse.reg");
    let (export, runner) = reg_export(reg_runner(), registry_with(&[(RegHive::Hkcu, MOUSE)]));

    let ExportedBranch { file, is_whole } = export
        .export(
            Some(&windir),
            RegHive::Hkcu,
            MOUSE,
            &out_file,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(is_whole);

    let content = reg_file_content(r"HKEY_CURRENT_USER\Control Panel\Mouse");
    assert_eq!(file.rel_path, PathBuf::from("mouse.reg"));
    assert_eq!(file.bytes, content.len() as u64);
    assert_eq!(file.blake3, blake3::hash(&content).to_hex().to_string());
    assert_eq!(std::fs::read(&out_file).unwrap(), content);

    let out = out_file.to_string_lossy().into_owned();
    let expected = ["export", r"HKCU\Control Panel\Mouse", &out, "/y"];
    assert_eq!(
        runner.calls(),
        [(REG_EXE.to_owned(), expected.map(str::to_owned).to_vec())]
    );
    assert_eq!(reg_exe(&windir), windir.join("System32").join(REG_EXE));
    // P1: only the output file is written.
    assert_eq!(
        files_under(dir.path()),
        [PathBuf::from("backup").join("mouse.reg")]
    );
}

#[tokio::test]
async fn missing_key_is_not_available_without_running_reg() {
    let dir = temp_dir();
    let (export, runner) = reg_export(reg_runner(), registry_with(&[]));
    let result = export
        .export(
            Some(dir.path()),
            RegHive::Hkcu,
            r"Software\NoSuchKey",
            &dir.path().join("out.reg"),
            &CancellationToken::new(),
        )
        .await;
    assert!(
        matches!(result, Err(ExportError::NotAvailable)),
        "{result:?}"
    );
    assert!(runner.calls().is_empty());
}

#[tokio::test]
async fn a_key_that_cannot_be_named_is_an_error_without_running_reg() {
    let key = "Software\\a\nb";
    let mut registry = MemRegistry::new();
    registry.add_key(RegHive::Hkcu, key);
    let dir = temp_dir();
    let (export, runner) = reg_export(reg_runner(), Arc::new(registry));
    let (out, cancel) = (dir.path().join("out.reg"), CancellationToken::new());
    for windir in [Some(dir.path()), None] {
        let result = export
            .export(windir, RegHive::Hkcu, key, &out, &cancel)
            .await;
        assert!(
            matches!(&result, Err(ExportError::Io(err)) if err.kind() == std::io::ErrorKind::InvalidInput),
            "{result:?}"
        );
    }
    assert!(runner.calls().is_empty());
    assert!(!out.exists());
}

#[tokio::test]
async fn key_gone_during_export_is_not_available() {
    let dir = temp_dir();
    let (export, _) = reg_export(
        failing_runner(1, "", "ERROR: key not found"),
        Arc::new(VanishingKey::default()),
    );
    let result = export
        .export(
            Some(dir.path()),
            RegHive::Hkcu,
            MOUSE,
            &dir.path().join("out.reg"),
            &CancellationToken::new(),
        )
        .await;
    assert!(
        matches!(result, Err(ExportError::NotAvailable)),
        "{result:?}"
    );
}

#[tokio::test]
async fn every_reg_exe_has_its_own_temporary_folder() {
    let dir = temp_dir();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let folders = Arc::clone(&seen);
    let runner = FakeCmdRunner::new().on(REG_EXE, move |cmd| {
        let [(tmp, a), (temp, b)] = cmd.get_envs() else {
            panic!("{:?}", cmd.get_envs());
        };
        assert_eq!((tmp.to_str(), temp.to_str()), (Some("TMP"), Some("TEMP")));
        assert_eq!(a, b);
        assert!(Path::new(a).is_dir());
        folders.lock().unwrap().push(PathBuf::from(a));
        std::fs::write(&cmd.get_args()[2], "x").unwrap();
        Ok(CmdOutput::default())
    });
    let (export, _) = reg_export(runner, Arc::new(mouse_registry()));
    let cancel = CancellationToken::new();
    for name in ["a.reg", "b.reg"] {
        let out_file = dir.path().join(name);
        export
            .export(Some(dir.path()), RegHive::Hkcu, MOUSE, &out_file, &cancel)
            .await
            .unwrap();
    }
    let seen = seen.lock().unwrap();
    assert_ne!(seen[0], seen[1]);
    assert!(seen.iter().all(|folder| !folder.exists()), "{seen:?}");
}

#[tokio::test]
async fn reg_exe_that_fails_falls_back_to_own_serializer() {
    let dir = temp_dir();
    let (export, runner) = reg_export(
        failing_runner(1, "", "cannot write the file"),
        Arc::new(mouse_registry()),
    );
    let out_file = dir.path().join("mouse.reg");
    let cancel = CancellationToken::new();
    let ExportedBranch { file, is_whole } = export
        .export(Some(dir.path()), RegHive::Hkcu, MOUSE, &out_file, &cancel)
        .await
        .unwrap();
    assert!(is_whole);
    assert_serialized_mouse(dir.path(), &out_file, &file);
    assert_eq!(runner.calls().len(), 1);
}

/// The own serializer would leave out the subkey: that is no success.
#[tokio::test]
async fn failing_reg_exe_is_process_failure_if_the_branch_is_not_readable() {
    let dir = temp_dir();
    let mut registry = mouse_registry();
    registry.add_denied_key(RegHive::Hkcu, r"Control Panel\Mouse\Secret");
    let registry = Arc::new(registry);
    let out_file = dir.path().join("out.reg");
    let cancel = CancellationToken::new();

    let (export, _) = reg_export(
        failing_runner(1, "", " access denied \r\n"),
        registry.clone(),
    );
    let result = export
        .export(Some(dir.path()), RegHive::Hkcu, MOUSE, &out_file, &cancel)
        .await;
    assert!(
        matches!(&result, Err(ExportError::ProcessFailed { code: 1, stderr }) if stderr == "access denied"),
        "{result:?}"
    );

    // Without stderr the reason is taken from stdout.
    let (export, _) = reg_export(failing_runner(5, "blocked by policy", ""), registry.clone());
    let result = export
        .export(Some(dir.path()), RegHive::Hkcu, MOUSE, &out_file, &cancel)
        .await;
    assert!(
        matches!(&result, Err(ExportError::ProcessFailed { code: 5, stderr }) if stderr == "blocked by policy"),
        "{result:?}"
    );
    assert!(!out_file.exists());

    // Exit code 0 without the file: the file cannot be described.
    let (export, _) = reg_export(failing_runner(0, "", ""), registry);
    let result = export
        .export(Some(dir.path()), RegHive::Hkcu, MOUSE, &out_file, &cancel)
        .await;
    assert!(matches!(result, Err(ExportError::Io(_))), "{result:?}");
}

/// `HKCU\Control Panel\Mouse` with two values, as the own serializer writes it.
fn mouse_registry() -> MemRegistry {
    let mut registry = MemRegistry::new();
    registry
        .set_string(RegHive::Hkcu, MOUSE, "DoubleClickSpeed", "500")
        .set_dword(RegHive::Hkcu, MOUSE, "Beep", 0);
    registry
}

const MOUSE_SERIALIZED: &str = "Windows Registry Editor Version 5.00\r\n\
    \r\n\
    [HKEY_CURRENT_USER\\Control Panel\\Mouse]\r\n\
    \"Beep\"=dword:00000000\r\n\
    \"DoubleClickSpeed\"=\"500\"\r\n\
    \r\n";

/// Checks that `out_file` (the only file in `dir`) holds [`MOUSE_SERIALIZED`].
fn assert_serialized_mouse(dir: &Path, out_file: &Path, file: &ExportedFile) {
    let content = reg_file::encode_reg_file(MOUSE_SERIALIZED);
    assert_eq!(std::fs::read(out_file).unwrap(), content);
    assert_eq!(file.rel_path, PathBuf::from(out_file.file_name().unwrap()));
    assert_eq!(file.bytes, content.len() as u64);
    assert_eq!(file.blake3, blake3::hash(&content).to_hex().to_string());
    assert_eq!(
        files_under(dir),
        [out_file.strip_prefix(dir).unwrap().to_path_buf()]
    );
}

#[tokio::test]
async fn unknown_windows_folder_uses_own_serializer() {
    let dir = temp_dir();
    let out_file = dir.path().join("out").join("mouse.reg");
    let (export, runner) = reg_export(reg_runner(), Arc::new(mouse_registry()));
    let ExportedBranch { file, is_whole } = export
        .export(
            None,
            RegHive::Hkcu,
            MOUSE,
            &out_file,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(is_whole);
    assert_serialized_mouse(dir.path(), &out_file, &file);
    assert!(runner.calls().is_empty());
}

#[tokio::test]
async fn reg_exe_that_cannot_start_falls_back_to_own_serializer() {
    let dir = temp_dir();
    let out_file = dir.path().join("mouse.reg");
    // No handler: the fake answers like a missing program (an i/o error at start).
    let (export, runner) = reg_export(FakeCmdRunner::new(), Arc::new(mouse_registry()));
    let ExportedBranch { file, is_whole } = export
        .export(
            Some(dir.path()),
            RegHive::Hkcu,
            MOUSE,
            &out_file,
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(is_whole);
    assert_serialized_mouse(dir.path(), &out_file, &file);
    assert_eq!(runner.calls().len(), 1);
}

#[tokio::test]
async fn registry_tools_policy_skips_reg_exe() {
    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";
    for (hive, value) in [(RegHive::Hkcu, 1), (RegHive::Hklm, 2)] {
        let dir = temp_dir();
        let out_file = dir.path().join("mouse.reg");
        let mut registry = mouse_registry();
        registry.set_dword(hive, POLICY, "DisableRegistryTools", value);
        let (export, runner) = reg_export(reg_runner(), Arc::new(registry));
        let ExportedBranch { file, is_whole } = export
            .export(
                Some(dir.path()),
                RegHive::Hkcu,
                MOUSE,
                &out_file,
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(is_whole);
        assert_serialized_mouse(dir.path(), &out_file, &file);
        assert!(runner.calls().is_empty(), "{hive:?}");
    }

    // The value 0 does not block reg.exe.
    let dir = temp_dir();
    let mut registry = MemRegistry::new();
    registry.add_key(RegHive::Hkcu, MOUSE).set_dword(
        RegHive::Hkcu,
        POLICY,
        "DisableRegistryTools",
        0,
    );
    let (export, runner) = reg_export(reg_runner(), Arc::new(registry));
    export
        .export(
            Some(dir.path()),
            RegHive::Hkcu,
            MOUSE,
            &dir.path().join("mouse.reg"),
            &CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(runner.calls().len(), 1);
}

#[tokio::test]
async fn timeout_and_unreadable_key_do_not_fall_back() {
    let dir = temp_dir();
    let out_file = dir.path().join("out.reg");
    let runner = FakeCmdRunner::new().on(REG_EXE, |_| Err(ExportError::Timeout));
    let (export, _) = reg_export(runner, Arc::new(mouse_registry()));
    let result = export
        .export(
            Some(dir.path()),
            RegHive::Hkcu,
            MOUSE,
            &out_file,
            &CancellationToken::new(),
        )
        .await;
    assert!(matches!(result, Err(ExportError::Timeout)), "{result:?}");

    // Fallback on a key without read access: an error, no file.
    let mut registry = MemRegistry::new();
    registry.add_denied_key(RegHive::Hkcu, MOUSE);
    let (export, _) = reg_export(reg_runner(), Arc::new(registry));
    let result = export
        .export(
            None,
            RegHive::Hkcu,
            MOUSE,
            &out_file,
            &CancellationToken::new(),
        )
        .await;
    assert!(
        matches!(&result, Err(ExportError::Io(err)) if err.kind() == std::io::ErrorKind::PermissionDenied),
        "{result:?}"
    );
    assert!(files_under(dir.path()).is_empty());
}

#[tokio::test]
async fn cancellation_before_export() {
    let dir = temp_dir();
    let registry = registry_with(&[(RegHive::Hkcu, MOUSE)]);
    let out_file = dir.path().join("out.reg");
    let (export, runner) = reg_export(reg_runner(), registry);

    let cancel = CancellationToken::new();
    cancel.cancel();
    for windir in [Some(dir.path()), None] {
        let result = export
            .export(windir, RegHive::Hkcu, MOUSE, &out_file, &cancel)
            .await;
        assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
    }
    assert!(runner.calls().is_empty());
    assert!(!out_file.exists());
}

#[cfg(not(windows))]
#[tokio::test]
async fn export_registry_off_windows_is_not_available() {
    let dir = temp_dir();
    let result = export_registry(
        RegHive::Hkcu,
        MOUSE,
        &dir.path().join("m.reg"),
        &CancellationToken::new(),
    )
    .await;
    assert!(
        matches!(result, Err(ExportError::NotAvailable)),
        "{result:?}"
    );
}
