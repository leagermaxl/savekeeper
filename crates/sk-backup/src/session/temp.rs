//! The temporary folder of the export and registry phases (SPEC-10 §4.3, SPEC-14 §4.5.3).
//!
//! It lies next to the `.partial`, never in it, so it cannot get into the backup, and is
//! named `*.partial` itself, as the elevation helper requires. For a network target or a
//! long path it is in the data folder.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use sk_core::path::to_extended;

use super::names::temp_name;
use crate::exports::real_path;

/// Longest path of the folder in the target. Programs that do not take a path over
/// `MAX_PATH` need room for `exports\<id>\<file>`.
const MAX_CHARS: usize = 150;

/// Base of the name in the data folder.
const DATA_BASE: &str = "backup";

/// Creates a new empty folder for the backup `name` in `target`, or in `data_dir` if
/// `target` is not suitable or `remote`. Returns its real path.
pub(super) fn create(
    target: &Path,
    remote: bool,
    name: &str,
    data_dir: &Path,
) -> io::Result<PathBuf> {
    if !remote {
        if let Some(path) = real_path(target)
            .ok()
            .filter(|real| is_suitable(real, name))
            .and_then(|real| create_in(&real, name).ok())
        {
            return Ok(path);
        }
    }
    fs::create_dir_all(to_extended(data_dir))?;
    create_in(&real_path(data_dir)?, DATA_BASE)
}

/// Local, and short enough with the name. A drive letter may still stand for a share.
fn is_suitable(folder: &Path, name: &str) -> bool {
    let folder = folder.to_string_lossy();
    let chars = folder.encode_utf16().count() + temp_name(name, 1).encode_utf16().count() + 1;
    !folder.starts_with(r"\\") && chars <= MAX_CHARS
}

/// Never uses a folder that exists: it belongs to someone else or to a crashed run.
fn create_in(folder: &Path, base: &str) -> io::Result<PathBuf> {
    let mut number = 1;
    loop {
        let path = folder.join(temp_name(base, number));
        match fs::create_dir(to_extended(&path)) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    }
}
