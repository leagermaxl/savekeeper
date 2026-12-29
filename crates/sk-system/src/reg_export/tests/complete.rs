//! Names that `reg.exe` leaves out although it reports a success (SPEC-06 T-06-18): what is
//! done about them, with a fake `reg.exe` and registry. `windows.rs` has the real ones.

use super::*;
use crate::exporters::test_util::reg_file_content;

const SUB: &str = r"Control Panel\Mouse\Sub";

/// `reg.exe` whose n-th run ends with code 0 and the n-th of these files.
fn writing(files: Vec<Vec<u8>>) -> FakeCmdRunner {
    let run = AtomicUsize::new(0);
    FakeCmdRunner::new().on(REG_EXE, move |cmd| {
        let run = run.fetch_add(1, Ordering::SeqCst);
        std::fs::write(&cmd.get_args()[2], &files[run]).unwrap();
        Ok(CmdOutput::default())
    })
}

/// A file with `HKCU\Control Panel\Mouse` and these lines.
fn mouse_file(lines: &str) -> Vec<u8> {
    let head = "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\";
    reg_file::encode_reg_file(&format!("{head}{MOUSE}]\r\n{lines}\r\n\r\n"))
}

/// Exports `HKCU\Control Panel\Mouse`: the result, the file and the number of runs of
/// `reg.exe`.
async fn export(files: Vec<Vec<u8>>, registry: MemRegistry) -> (ExportedBranch, Vec<u8>, usize) {
    let dir = temp_dir();
    let out_file = dir.path().join("mouse.reg");
    let (export, runner) = reg_export(writing(files), Arc::new(registry));
    let cancel = CancellationToken::new();
    let branch = export
        .export(Some(dir.path()), RegHive::Hkcu, MOUSE, &out_file, &cancel)
        .await
        .unwrap();
    let content = std::fs::read(&out_file).unwrap();
    assert_eq!(
        branch.file.blake3,
        blake3::hash(&content).to_hex().to_string()
    );
    assert_eq!(files_under(dir.path()), [PathBuf::from("mouse.reg")]);
    (branch, content, runner.calls().len())
}

#[tokio::test]
async fn a_file_with_all_names_stays() {
    // Another case and other data are no difference.
    let file = mouse_file("\"BEEP\"=\"x\"\r\n\"doubleclickspeed\"=hex:01");
    let (branch, content, runs) = export(vec![file.clone()], mouse_registry()).await;
    assert!(branch.is_whole);
    assert_eq!((content, runs), (file, 1));
}

#[tokio::test]
async fn a_lost_value_or_subkey_makes_the_own_serializer_write_the_branch() {
    let value = mouse_file("\"Beep\"=dword:00000000");
    let (branch, content, runs) = export(vec![value.clone(), value], mouse_registry()).await;
    assert!(branch.is_whole);
    assert_eq!(content, reg_file::encode_reg_file(MOUSE_SERIALIZED));
    assert_eq!(runs, 2);

    // Text that looks like the lost names is not taken for them.
    let text = "\"Beep\"=\"\r\n\\\"DoubleClickSpeed\\\"=\\\"1\\\"\r\n\r\n\
        [HKEY_CURRENT_USER\\\\Control Panel\\\\Mouse\\\\Sub]\r\n\"\r\n\"DoubleClickSpeed\"=\"\"";
    let mut registry = mouse_registry();
    registry.set_dword(RegHive::Hkcu, SUB, "in", 1);
    let file = mouse_file(text);
    let (branch, content, _) = export(vec![file.clone(), file], registry).await;
    assert!(branch.is_whole);
    let content = String::from_utf8_lossy(&content).replace('\0', "");
    assert!(content.contains("Mouse\\Sub]\r\n\"in\"="), "{content}");
}

/// The file of another key, as from a shared temporary folder.
#[tokio::test]
async fn a_file_of_another_key_is_replaced() {
    let file = reg_file_content(r"HKEY_CURRENT_USER\Control Panel\Keyboard");
    let (branch, content, _) = export(vec![file.clone(), file], mouse_registry()).await;
    assert!(branch.is_whole);
    assert_eq!(content, reg_file::encode_reg_file(MOUSE_SERIALIZED));
}

#[tokio::test]
async fn a_name_that_came_during_the_export_is_no_loss() {
    // The second run has it.
    let first = mouse_file("\"Beep\"=dword:00000000");
    let second = mouse_file("\"Beep\"=dword:00000000\r\n\"DoubleClickSpeed\"=\"1\"");
    let (branch, content, runs) = export(vec![first, second.clone()], mouse_registry()).await;
    assert!(branch.is_whole);
    assert_eq!((content, runs), (second, 2));
}

/// The second file has the key that came during the first run, but not its long name.
#[tokio::test]
async fn another_loss_in_the_second_run_is_a_loss() {
    let long = "v".repeat(300);
    let mut registry = mouse_registry();
    registry.set_dword(RegHive::Hkcu, SUB, &long, 1);
    let values = "\"Beep\"=dword:00000000\r\n\"DoubleClickSpeed\"=\"1\"";
    let first = mouse_file(values);
    let second = mouse_file(&format!("{values}\r\n\r\n[HKEY_CURRENT_USER\\{SUB}]"));
    let (branch, content, runs) = export(vec![first, second], registry).await;
    assert!(branch.is_whole);
    assert_eq!(runs, 2);
    let content = String::from_utf8_lossy(&content).replace('\0', "");
    assert!(
        content.contains(&format!("\"{long}\"=dword:00000001\r\n")),
        "{content}"
    );
}

/// All names are there, but the last value is not whole.
#[tokio::test]
async fn a_file_cut_in_its_last_value_is_replaced() {
    let mut file = mouse_file("\"DoubleClickSpeed\"=\"1\"\r\n\"Beep\"=dword:00000000");
    file.truncate(file.len() - 2 * "0000\r\n\r\n".len());
    let (branch, content, runs) = export(vec![file.clone(), file], mouse_registry()).await;
    assert!(branch.is_whole);
    assert_eq!(runs, 2);
    assert_eq!(content, reg_file::encode_reg_file(MOUSE_SERIALIZED));
}

#[tokio::test]
async fn what_nobody_can_save_is_reported() {
    // The own serializer saves the lost value, but not the subkey.
    let file = mouse_file("\"Beep\"=dword:00000000");
    let mut registry = mouse_registry();
    registry.add_denied_key(RegHive::Hkcu, SUB);
    let (branch, content, _) = export(vec![file.clone(), file], registry).await;
    assert!(!branch.is_whole);
    assert_eq!(content, reg_file::encode_reg_file(MOUSE_SERIALIZED));

    // A name with a line break cannot be restored, although `reg.exe` writes it.
    let file = mouse_file(
        "\"Beep\"=dword:00000000\r\n\"DoubleClickSpeed\"=\"1\"\r\n\"a\r\nb\"=dword:00000001",
    );
    let mut registry = mouse_registry();
    registry.set_dword(RegHive::Hkcu, MOUSE, "a\nb", 1);
    let (branch, content, _) = export(vec![file.clone(), file], registry).await;
    assert!(!branch.is_whole);
    assert_eq!(content, reg_file::encode_reg_file(MOUSE_SERIALIZED));
}

/// The subkey `Sub` cannot be opened for its data, and the names say that a value is lost.
struct NoData(MemRegistry);

impl KeyReader for NoData {
    fn names(
        &self,
        hive: RegHive,
        path: &[u16],
    ) -> std::io::Result<Option<keys::Listed<Vec<u16>>>> {
        let registry: &dyn RegistryReader = &self.0;
        keys::ReaderKeys(registry).names(hive, path)
    }

    fn content(&self, _: RegHive, _: &[u16]) -> keys::ReadContent {
        Err(std::io::Error::other("no data"))
    }
}

#[tokio::test]
async fn the_file_of_reg_exe_stays_if_the_own_serializer_fails() {
    let dir = temp_dir();
    let out_file = dir.path().join("mouse.reg");
    let file = mouse_file("\"Beep\"=dword:00000000");
    let (mut export, _) = reg_export(
        writing(vec![file.clone(), file.clone()]),
        Arc::new(mouse_registry()),
    );
    export.keys = Arc::new(NoData(mouse_registry()));
    let cancel = CancellationToken::new();
    let branch = export
        .export(Some(dir.path()), RegHive::Hkcu, MOUSE, &out_file, &cancel)
        .await
        .unwrap();
    assert!(!branch.is_whole);
    assert_eq!(branch.file.bytes, file.len() as u64);
    assert_eq!(std::fs::read(&out_file).unwrap(), file);
}

/// What the own serializer leaves out without `reg.exe` is reported too.
#[tokio::test]
async fn the_only_way_may_be_incomplete() {
    let dir = temp_dir();
    let mut registry = mouse_registry();
    registry.add_denied_key(RegHive::Hkcu, SUB);
    let (export, _) = reg_export(reg_runner(), Arc::new(registry));
    let out_file = dir.path().join("mouse.reg");
    let cancel = CancellationToken::new();
    let branch = export
        .export(None, RegHive::Hkcu, MOUSE, &out_file, &cancel)
        .await
        .unwrap();
    assert!(!branch.is_whole);
    assert_serialized_mouse(dir.path(), &out_file, &branch.file);
}

/// Cancels while the names of the first key are read.
struct Cancelling(MemRegistry, CancellationToken);

impl KeyReader for Cancelling {
    fn names(
        &self,
        hive: RegHive,
        path: &[u16],
    ) -> std::io::Result<Option<keys::Listed<Vec<u16>>>> {
        self.1.cancel();
        let registry: &dyn RegistryReader = &self.0;
        keys::ReaderKeys(registry).names(hive, path)
    }

    fn content(&self, _: RegHive, _: &[u16]) -> keys::ReadContent {
        panic!("the export goes on");
    }
}

#[tokio::test]
async fn the_comparison_can_be_cancelled() {
    let dir = temp_dir();
    let mut registry = mouse_registry();
    registry.add_key(RegHive::Hkcu, SUB);
    let (mut export, runner) = reg_export(reg_runner(), Arc::new(registry.clone()));
    let cancel = CancellationToken::new();
    export.keys = Arc::new(Cancelling(registry, cancel.clone()));
    let out_file = dir.path().join("mouse.reg");
    let result = export
        .export(Some(dir.path()), RegHive::Hkcu, MOUSE, &out_file, &cancel)
        .await;
    assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
    assert_eq!(runner.calls().len(), 1);
}
