//! Checks of task folders on the disk (SPEC-14 §4.5.3), with real links and rights.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use super::guard::*;
use super::os::{
    command_line, create_private_file, decode_oem, final_path, random, system_dir, Caller,
};
use super::task::Refusal;
use super::ElevatedTask;

/// A fresh folder under `<workspace>/target/tmp`, by its real path.
pub(super) struct Temp {
    _dir: tempfile::TempDir,
    pub(super) path: PathBuf,
    pub(super) caller: Arc<Caller>,
}

impl Temp {
    pub(super) fn new() -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("sk-core-elevation-")
            .tempdir_in(std::path::absolute(base).unwrap())
            .unwrap();
        let caller = Arc::new(Caller::current().unwrap());
        let path = real_dir(&caller, dir.path()).unwrap();
        Self {
            _dir: dir,
            path,
            caller,
        }
    }

    pub(super) fn dir(&self, relative: &str) -> PathBuf {
        let path = self.path.join(relative);
        fs::create_dir_all(&path).unwrap();
        path
    }

    pub(super) fn file(&self, relative: &str) -> PathBuf {
        let path = self.path.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"x").unwrap();
        path
    }

    /// Checks an export with `<temp>\data` as the data folder.
    pub(super) fn export(&self, out_dir: impl Into<PathBuf>) -> Result<Prepared, Refusal> {
        let out_dir = out_dir.into();
        self.prepare(&ElevatedTask::ExportDrivers { out_dir })
    }

    fn restore(&self, dir: impl Into<PathBuf>) -> Result<Prepared, Refusal> {
        self.prepare(&ElevatedTask::RestoreDrivers { dir: dir.into() })
    }

    fn prepare(&self, task: &ElevatedTask) -> Result<Prepared, Refusal> {
        prepare(task, &self.caller, &[self.path.join("data")])
    }
}

fn refusal(result: Result<Prepared, Refusal>) -> Refusal {
    match result {
        Ok(prepared) => panic!("accepted: {prepared:?}"),
        Err(refusal) => refusal,
    }
}

pub(super) fn junction(link: &Path, target: &Path) {
    let status = Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([link, target])
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn export_folder_is_accepted_and_held() {
    let temp = Temp::new();
    for relative in [r"S-1.partial\system\drivers", r"data\tmp\drivers"] {
        let out_dir = temp.dir(relative);
        let prepared = temp.export(&out_dir).unwrap();
        assert_eq!(
            prepared.action,
            Action::Export {
                out_dir: out_dir.clone()
            }
        );

        // Neither the folder nor a parent can be replaced while the task runs.
        let parent = out_dir.parent().unwrap();
        assert!(fs::rename(&out_dir, temp.path.join("moved")).is_err());
        assert!(fs::rename(parent, temp.path.join("moved")).is_err());
        assert!(fs::remove_dir(&out_dir).is_err());
        // Files can be written.
        fs::create_dir(out_dir.join("pkg")).unwrap();
        fs::write(out_dir.join(r"pkg\a.inf"), b"x").unwrap();
        fs::write(out_dir.join("b.inf"), b"x").unwrap();

        drop(prepared);
        assert_eq!(fs::read_dir(&out_dir).unwrap().count(), 2, "marker left");
        fs::rename(&out_dir, temp.path.join("moved")).unwrap();
        fs::rename(temp.path.join("moved"), &out_dir).unwrap();
    }
}

#[test]
fn export_outside_the_allowed_folders_is_refused() {
    let temp = Temp::new();
    let data = temp.dir("data");
    for path in [
        temp.dir("other"),
        temp.dir("database"),
        data,
        temp.dir("S-1.partial"),
        system_dir().unwrap(),
    ] {
        assert_eq!(refusal(temp.export(path)), Refusal::PathRoot);
    }
}

#[test]
fn export_path_must_be_plain() {
    let temp = Temp::new();
    let out_dir = temp.dir(r"S-1.partial\drivers");
    let text = out_dir.to_str().unwrap();
    for path in [
        r"S-1.partial\drivers".to_owned(),
        format!(r"{text}\..\drivers"),
        format!(r"{text}\"),
        format!(r"\\?\{text}"),
        format!(r"\\localhost\{}", text.replacen(':', "$", 1)),
        text.replace('\\', "/"),
    ] {
        assert_eq!(refusal(temp.export(&path)), Refusal::PathForm, "{path}");
    }
}

#[test]
fn export_folder_must_exist_and_be_empty() {
    let temp = Temp::new();
    assert!(matches!(
        refusal(temp.export(temp.path.join(r"S.partial\none"))),
        Refusal::Folder(_)
    ));
    let file = temp.file(r"S.partial\file");
    assert!(matches!(refusal(temp.export(file)), Refusal::Folder(_)));
    let full = temp.file(r"S.partial\full\a.txt");
    assert_eq!(
        refusal(temp.export(full.parent().unwrap())),
        Refusal::NotEmpty
    );
}

#[test]
fn links_are_refused_anywhere_in_the_path() {
    let temp = Temp::new();
    let target = temp.dir(r"target\sub");
    let partial = temp.dir("S-1.partial");

    junction(&partial.join("drivers"), &target);
    let linked = temp.export(partial.join("drivers"));
    assert_eq!(refusal(linked), Refusal::PathLink);

    junction(&partial.join("system"), target.parent().unwrap());
    let linked = temp.export(partial.join(r"system\sub"));
    assert_eq!(refusal(linked), Refusal::PathLink);

    // The refusals have left nothing behind the links.
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
}

#[test]
fn a_folder_the_caller_cannot_write_is_refused() {
    let temp = Temp::new();
    let out_dir = temp.dir(r"S-1.partial\drivers");
    let status = Command::new("icacls")
        .arg(&out_dir)
        .args(["/deny", "*S-1-1-0:(WD,AD)"])
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        refusal(temp.export(out_dir)),
        Refusal::Folder("os error 5".to_owned())
    );
}

#[test]
fn restore_folder_needs_a_backup_and_inf_files() {
    let temp = Temp::new();
    let inf = temp.file(r"SaveKeeper-1\system\drivers\pkg\oem1.INF");
    let dir = temp.path.join(r"SaveKeeper-1\system\drivers");
    assert_eq!(refusal(temp.restore(&dir)), Refusal::PathRoot);

    temp.file(r"SaveKeeper-1\manifest.json");
    let prepared = temp.restore(&dir).unwrap();
    assert_eq!(prepared.action, Action::Restore { dir: dir.clone() });
    assert!(fs::rename(&dir, temp.path.join("moved")).is_err());
    drop(prepared);

    // Only `system\drivers` of a backup, not any folder in it.
    let other = temp.file(r"SaveKeeper-1\files\x\a.inf");
    assert_eq!(
        refusal(temp.restore(other.parent().unwrap())),
        Refusal::PathRoot
    );

    fs::rename(&inf, inf.with_extension("txt")).unwrap();
    assert_eq!(refusal(temp.restore(&dir)), Refusal::NoInf);

    let unpacked = temp.file(r"data\tmp\x\a.inf");
    assert!(temp.restore(unpacked.parent().unwrap()).is_ok());
}

#[test]
fn restore_through_a_link_is_refused() {
    let temp = Temp::new();
    temp.file(r"real\a.inf");
    temp.file(r"SaveKeeper-1\manifest.json");
    let system = temp.dir(r"SaveKeeper-1\system");
    junction(&system.join("drivers"), &temp.path.join("real"));
    assert_eq!(
        refusal(temp.restore(system.join("drivers"))),
        Refusal::PathLink
    );
    let data = temp.dir("data");
    junction(&data.join("x"), &temp.path.join("real"));
    assert_eq!(refusal(temp.restore(data.join("x"))), Refusal::PathLink);
}

#[test]
fn private_file_is_for_the_user_only() {
    let temp = Temp::new();
    let path = temp.path.join("task.json");
    drop(create_private_file(&path).unwrap());
    let output = Command::new("icacls").arg(&path).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    // One entry with full access, nothing inherited.
    assert_eq!(text.matches(":(").count(), 1, "{text}");
    assert_eq!(text.matches(":(F)").count(), 1, "{text}");
    assert!(create_private_file(&path).is_err());
    let file = open_exact_file(&temp.caller, &path).unwrap();
    assert_eq!(final_path(&file).unwrap(), path);
}

#[test]
fn small_helpers() {
    let system = system_dir().unwrap();
    assert!(system.join("pnputil.exe").is_file(), "{system:?}");
    assert_ne!(random::<32>().unwrap(), random::<32>().unwrap());
    assert_eq!(decode_oem(b""), "");
    assert_eq!(decode_oem(b"driver 1\r\n"), "driver 1\r\n");

    let line = |params: &[&str]| command_line(&params.iter().map(Into::into).collect::<Vec<_>>());
    assert_eq!(
        line(&["--pipe", r"C:\a b\c.json"]).unwrap(),
        r#""--pipe" "C:\a b\c.json""#
    );
    assert!(line(&[r#"a" "b"#]).is_err());
    assert!(line(&[r"C:\a\"]).is_err());
}
