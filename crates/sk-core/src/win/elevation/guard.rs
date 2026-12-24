//! Checks of the folder of a task on the disk (SPEC-14 §4.5.3), and the handles that keep
//! it in place while the task runs.
//!
//! A check of a path is only worth something if the path still means the same when
//! the task uses it:
//! - everything is opened with the rights of the caller, and the real path of the opened
//!   handle must be the path of the task, so no part of it is a junction, a symbolic link,
//!   a substituted drive or a network share;
//! - the open handle (without `FILE_SHARE_DELETE`) keeps the folder and all its parents
//!   from being renamed or deleted;
//! - a folder can become a junction only while it is empty: the export folder holds an
//!   open marker file, the restore folder its `*.inf` files.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    SECURITY_IDENTIFICATION,
};

use super::os::{final_path, Caller};
use super::task::Refusal;
use super::{paths, ElevatedTask};
use crate::config::DataDir;
use crate::path::{eq_ci, to_extended};

/// Name of the marker file in the export folder; it deletes itself when closed.
pub(super) const MARKER: &str = ".savekeeper-elevated";

/// File in the root of a backup (SPEC-10 §4.2).
const BACKUP_MANIFEST: &str = "manifest.json";

/// Entries looked at when searching for `*.inf`.
const MAX_INF_SEARCH: usize = 200_000;

/// What [`super::exec`] does after the checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Action {
    Export {
        out_dir: PathBuf,
    },
    Restore {
        dir: PathBuf,
    },
    #[cfg(test)]
    Noop {
        hang: bool,
    },
    #[cfg(test)]
    FakeExport {
        out_dir: PathBuf,
        staging: PathBuf,
        stuck: PathBuf,
    },
}

/// A checked task. The folder stays as it was checked until this is dropped.
#[derive(Debug)]
pub(super) struct Prepared {
    pub(super) action: Action,
    _held: Vec<File>,
}

/// The data folders a program with this exe can have for the user of `caller`
/// (SPEC-01 §4.8.1), as real paths; the ones that do not exist are left out.
pub(super) fn data_dirs(caller: &Caller, exe: &Path) -> Vec<PathBuf> {
    let Some(exe_dir) = exe.parent() else {
        return Vec::new();
    };
    DataDir::candidates(exe_dir, caller.local_app_data().as_deref())
        .iter()
        .filter_map(|dir| real_dir(caller, dir).ok())
        .collect()
}

/// The real path of an existing folder.
pub(super) fn real_dir(caller: &Caller, dir: &Path) -> io::Result<PathBuf> {
    final_path(&open_dir(caller, dir, FILE_LIST_DIRECTORY.0)?)
}

/// Checks a task for `caller`; `data_dirs` are the real paths of [`data_dirs`].
pub(super) fn prepare(
    task: &ElevatedTask,
    caller: &Caller,
    data_dirs: &[PathBuf],
) -> Result<Prepared, Refusal> {
    match task {
        ElevatedTask::ExportDrivers { out_dir } => {
            let text = plain(out_dir)?;
            if !paths::is_inside_partial(text) && !in_data_dir(text, data_dirs) {
                return Err(Refusal::PathRoot);
            }
            let write = FILE_LIST_DIRECTORY.0 | FILE_ADD_FILE.0 | FILE_ADD_SUBDIRECTORY.0;
            // The caller must be able to write here itself.
            open_exact_dir(caller, out_dir, write)?;
            let dir = open_exact_dir(caller, out_dir, FILE_LIST_DIRECTORY.0)?;
            let marker = create_marker(caller, out_dir)?;
            // After the marker: from now on the folder cannot become a junction.
            if !is_empty(caller, out_dir).map_err(folder)? {
                return Err(Refusal::NotEmpty);
            }
            Ok(Prepared {
                action: Action::Export {
                    out_dir: out_dir.clone(),
                },
                _held: vec![marker, dir],
            })
        }
        ElevatedTask::RestoreDrivers { dir } => {
            let text = plain(dir)?;
            let backup = paths::backup_of_drivers(text).map(Path::new);
            if !in_data_dir(text, data_dirs) && !backup.is_some_and(|b| is_backup(caller, b)) {
                return Err(Refusal::PathRoot);
            }
            let held = open_exact_dir(caller, dir, FILE_LIST_DIRECTORY.0)?;
            if !has_inf(caller, dir).map_err(folder)? {
                return Err(Refusal::NoInf);
            }
            Ok(Prepared {
                action: Action::Restore { dir: dir.clone() },
                _held: vec![held],
            })
        }
        #[cfg(test)]
        ElevatedTask::Noop { hang } => Ok(Prepared {
            action: Action::Noop { hang: *hang },
            _held: Vec::new(),
        }),
        #[cfg(test)]
        ElevatedTask::FakeExport {
            out_dir,
            staging,
            stuck,
        } => {
            let out_dir = out_dir.clone();
            let export = ElevatedTask::ExportDrivers {
                out_dir: out_dir.clone(),
            };
            let mut prepared = prepare(&export, caller, data_dirs)?;
            prepared.action = Action::FakeExport {
                out_dir,
                staging: staging.clone(),
                stuck: stuck.clone(),
            };
            Ok(prepared)
        }
    }
}

/// Opens a file for reading that nobody can change meanwhile; `path` must be its real path.
pub(super) fn open_exact_file(caller: &Caller, path: &Path) -> Result<File, Refusal> {
    let file = caller
        .run_as(|| {
            options()
                .read(true)
                .share_mode(FILE_SHARE_READ.0)
                .open(to_extended(path))
        })
        .map_err(|e| Refusal::TaskFile(describe(&e)))?;
    is_exact(&file, path)?;
    Ok(file)
}

/// Error kind and code, without the path.
pub(super) fn describe(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(code) => format!("os error {code}"),
        None => error.kind().to_string(),
    }
}

/// Options for every file named by a task: if the path led to a pipe, its server could
/// only identify this process, not act with its rights.
pub(super) fn options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.security_qos_flags(SECURITY_IDENTIFICATION.0);
    options
}

fn folder(error: io::Error) -> Refusal {
    Refusal::Folder(describe(&error))
}

fn plain(path: &Path) -> Result<&str, Refusal> {
    path.to_str()
        .filter(|text| paths::is_plain_absolute(text))
        .ok_or(Refusal::PathForm)
}

fn in_data_dir(path: &str, data_dirs: &[PathBuf]) -> bool {
    data_dirs
        .iter()
        .filter_map(|dir| dir.to_str())
        .any(|dir| paths::is_inside(path, dir))
}

fn open_dir(caller: &Caller, dir: &Path, access: u32) -> io::Result<File> {
    caller.run_as(|| open_dir_here(dir, access))
}

/// Opens a folder with the current rights of the thread.
fn open_dir_here(dir: &Path, access: u32) -> io::Result<File> {
    let file = options()
        .access_mode(access | FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(to_extended(dir))?;
    if file.metadata()?.is_dir() {
        Ok(file)
    } else {
        Err(io::ErrorKind::NotADirectory.into())
    }
}

/// Opens and holds a folder of this process, with its own rights.
pub(super) fn open_own_dir(dir: &Path) -> io::Result<File> {
    let file = open_dir_here(dir, FILE_LIST_DIRECTORY.0)?;
    is_exact(&file, dir).map_err(io::Error::other)?;
    Ok(file)
}

/// Opens a file of this process for reading, with its own rights; a link is not followed.
/// Shares deletion: the watchdog may have to remove the file during a stuck copy.
pub(super) fn open_own_file(path: &Path) -> io::Result<File> {
    options()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(to_extended(path))
}

/// Creates a folder that does not exist yet as the caller, and holds it.
pub(super) fn new_dir(caller: &Caller, dir: &Path) -> Result<File, Refusal> {
    caller
        .run_as(|| std::fs::create_dir(to_extended(dir)))
        .map_err(folder)?;
    open_exact_dir(caller, dir, FILE_LIST_DIRECTORY.0)
}

/// Creates a file that does not exist yet as the caller. An existing link counts as
/// existing, even if its target is missing.
pub(super) fn create_new_file(caller: &Caller, path: &Path) -> Result<File, Refusal> {
    let file = caller
        .run_as(|| {
            options()
                .write(true)
                .create_new(true)
                .share_mode(FILE_SHARE_READ.0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
                .open(to_extended(path))
        })
        .map_err(folder)?;
    is_exact(&file, path)?;
    Ok(file)
}

/// Opens a folder whose real path is `dir`.
fn open_exact_dir(caller: &Caller, dir: &Path, access: u32) -> Result<File, Refusal> {
    let file = open_dir(caller, dir, access).map_err(folder)?;
    is_exact(&file, dir)?;
    Ok(file)
}

pub(super) fn is_exact(file: &File, path: &Path) -> Result<(), Refusal> {
    match final_path(file) {
        Ok(real) if eq_ci(&real, path) => Ok(()),
        _ => Err(Refusal::PathLink),
    }
}

/// Creates the marker in `dir` as the caller: while it is open, `dir` is not empty and
/// cannot become a junction.
pub(super) fn create_marker(caller: &Caller, dir: &Path) -> Result<File, Refusal> {
    let path = dir.join(MARKER);
    let file = caller
        .run_as(|| {
            options()
                .write(true)
                .access_mode(GENERIC_WRITE.0 | DELETE.0)
                .create_new(true)
                .share_mode(FILE_SHARE_READ.0)
                .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
                .open(to_extended(&path))
        })
        .map_err(folder)?;
    is_exact(&file, &path)?;
    Ok(file)
}

fn is_empty(caller: &Caller, dir: &Path) -> io::Result<bool> {
    caller.run_as(|| {
        for entry in std::fs::read_dir(to_extended(dir))? {
            if entry?.file_name() != MARKER {
                return Ok(false);
            }
        }
        Ok(true)
    })
}

/// Whether `dir` is the root of a backup in a folder: it has a manifest file.
fn is_backup(caller: &Caller, dir: &Path) -> bool {
    let manifest = dir.join(BACKUP_MANIFEST);
    open_exact_file(caller, &manifest)
        .is_ok_and(|file| file.metadata().is_ok_and(|meta| meta.is_file()))
}

/// Whether there is an `*.inf` file in `dir` or below; links are not followed.
fn has_inf(caller: &Caller, dir: &Path) -> io::Result<bool> {
    let mut pending = vec![dir.to_path_buf()];
    let mut seen = 0;
    caller.run_as(|| {
        while let Some(folder) = pending.pop() {
            for entry in std::fs::read_dir(to_extended(&folder))? {
                let entry = entry?;
                seen += 1;
                if seen > MAX_INF_SEARCH {
                    return Ok(false);
                }
                let kind = entry.file_type()?;
                let path = folder.join(entry.file_name());
                if kind.is_dir() {
                    pending.push(path);
                } else if kind.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("inf"))
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })
}
