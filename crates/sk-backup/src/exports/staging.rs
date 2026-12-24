//! Temporary folders of the exports: one per exporter, side by side as in
//! `system/` of the backup, because some exporters read the files of others
//! (SPEC-06 §4.3, §4.7).

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use sk_core::path::to_extended;

use crate::archive_path::escape_name;

/// Name of the folder in the temporary folder of the caller.
const NAME: &str = "exports";

/// A new folder that is removed with everything in it on drop, also when the backup
/// is dropped while an export runs: the files may hold Wi-Fi keys.
#[derive(Debug)]
pub(super) struct Staging {
    path: PathBuf,
}

impl Staging {
    /// Creates `exports` in `temp_dir`, or `exports-2`, … if the name is taken: a
    /// folder of someone else is neither used nor removed.
    pub fn create(temp_dir: &Path) -> io::Result<Self> {
        let base = real_path(temp_dir)?;
        let mut name = NAME.to_owned();
        let mut n = 2u32;
        loop {
            let path = base.join(&name);
            match fs::create_dir(to_extended(&path)) {
                Ok(()) => return Ok(Self { path }),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    name = format!("{NAME}-{n}");
                    n += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// The folder of an exporter, created on first use.
    pub fn folder(&self, exporter_id: &str) -> io::Result<PathBuf> {
        let path = self.path.join(&*escape_name(exporter_id));
        match fs::create_dir(to_extended(&path)) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => Err(e),
            _ => Ok(path),
        }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        remove(&self.path);
    }
}

/// Removes a folder of the phase; links in it are removed, not followed. A failure
/// cannot be reported: the folder of the caller is removed with whatever is left.
pub(super) fn remove(folder: &Path) {
    let _ = fs::remove_dir_all(to_extended(folder));
}

/// Whether nothing is in `folder`.
pub(super) fn is_empty(folder: &Path) -> io::Result<bool> {
    Ok(fs::read_dir(to_extended(folder))?.next().is_none())
}

/// The path without links, substituted drives and short names, and without `\\?\`:
/// the elevation helper accepts no other (SPEC-14 §4.5), and not every program
/// understands the prefix.
pub(super) fn real_path(path: &Path) -> io::Result<PathBuf> {
    let real = fs::canonicalize(path)?;
    let Some(rest) = real.to_str().and_then(|text| text.strip_prefix(r"\\?\")) else {
        return Ok(real);
    };
    Ok(match rest.strip_prefix(r"UNC\") {
        Some(share) => PathBuf::from(format!(r"\\{share}")),
        None if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        None => real,
    })
}
