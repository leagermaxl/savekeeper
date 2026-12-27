//! Moves of files of the user, for a restore and its rollback (SPEC-13 §4.3).

use std::fs::{self, FileTimes, Metadata};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::time::SystemTime;

use sk_backup::RetryPolicy;
use sk_core::fs::set_attributes;
use sk_core::path::to_extended;

use super::retry::{is_locked, retry};
use super::temp::open_for_times;
use crate::mapping::Guard;

/// Moves files between folders that must be real ones.
pub(super) struct Mover<'a> {
    pub guard: &'a Guard<'a>,
    /// Moves a file on its volume, but never replaces one.
    pub rename: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
    pub retry_locked: &'a RetryPolicy,
}

impl Mover<'_> {
    /// Moves a file; neither path may have a link. That is checked before every attempt: a
    /// folder that became a link would lead the file to another place.
    pub fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        for path in [from, to] {
            let folder = path.parent().unwrap_or(path);
            if self.guard.real_now(folder)? != *folder {
                return Err(io::Error::other("its folder is another one now"));
            }
        }
        (self.rename)(from, to)
    }

    /// Virus scanners hold new files for a moment. This cannot be cancelled: the old file may
    /// be away.
    pub fn rename_waiting(&self, from: &Path, to: &Path) -> io::Result<()> {
        let is_temporary = |e: &io::Error| is_locked(e) || e.kind() == ErrorKind::PermissionDenied;
        let rename = || self.rename(from, to);
        retry(self.retry_locked, None, is_temporary, rename)
            .unwrap_or_else(|| Err(ErrorKind::Interrupted.into()))
    }
}

/// What a move changes about a file. Windows gives every moved file the attribute `ARCHIVE`,
/// and for 15 s the creation time of the one that had its name before.
pub(super) struct FileLook(Option<(u32, Option<SystemTime>)>);

impl FileLook {
    pub fn of(path: &Path) -> Self {
        let meta = fs::symlink_metadata(to_extended(path)).ok();
        Self(meta.map(|meta| (attributes(&meta), meta.created().ok())))
    }

    /// Gives the moved file at `path` back what it had. The content is safe already, so a
    /// failure is no reason to call the move failed.
    pub fn put_back(&self, path: &Path) {
        const ARCHIVE: u32 = 0x20;
        /// Those that `SetFileAttributesW` sets.
        const SETTABLE: u32 = 0x0018_3127;
        let (true, Some((attributes, created))) = (cfg!(windows), self.0) else {
            return;
        };
        if let Some(created) = created {
            let _ = open_for_times(path).and_then(|file| file.set_times(created_at(created)));
        }
        if attributes & ARCHIVE == 0 {
            let _ = set_attributes(path, attributes & SETTABLE);
        }
    }
}

#[cfg(windows)]
fn created_at(time: SystemTime) -> FileTimes {
    use std::os::windows::fs::FileTimesExt;
    FileTimes::new().set_created(time)
}

#[cfg(not(windows))]
fn created_at(_: SystemTime) -> FileTimes {
    FileTimes::new()
}

/// `FILE_ATTRIBUTE_*` flags; 0 outside Windows.
#[cfg(windows)]
pub(super) fn attributes(meta: &Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(meta)
}

#[cfg(not(windows))]
pub(super) fn attributes(_: &Metadata) -> u32 {
    0
}
