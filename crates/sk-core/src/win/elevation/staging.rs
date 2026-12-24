//! The folder `pnputil` exports to, and the copy from there to the user (SPEC-14 §4.5.3).
//!
//! With administrator rights `pnputil` must not write where a user can: a junction put in
//! place of a package folder would send the files anywhere. So it writes to a folder only
//! administrators can open, and the files are copied with the rights of the caller:
//! - sources are opened as this process, destinations as the caller, one closure per
//!   open call; reading and writing then use the open handles;
//! - every destination folder is created new, checked by its real path and held with a
//!   marker file, so it cannot be renamed or turned into a junction during the copy;
//! - every file is created new and its real path is checked before a byte is written.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use tokio::sync::mpsc::UnboundedSender;
use uuid::Uuid;

use super::guard::{
    create_marker, create_new_file, describe, new_dir, open_own_dir, open_own_file, MARKER,
};
use super::os::{create_dir_with, random, windows_dir, Caller};
use super::task::Refusal;
use super::watchdog::Cleanup;
use crate::path::{eq_ci, to_extended};
use crate::CancellationToken;

/// Owner and full access: Administrators; full access: SYSTEM; nothing inherited from
/// `Temp`. The owner is explicit because an owner can always change the rights.
const ADMIN_ONLY: &str = "O:BAG:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)";

/// Deepest folder below the export folder; `pnputil` makes a few levels.
const MAX_DEPTH: usize = 64;

/// Size of one read; a stop is noticed between two of them.
const CHUNK: usize = 1024 * 1024;

/// What a running task tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Note {
    /// For the user of the main process.
    Progress(String),
    /// Only for the log.
    Log(String),
}

/// The export folder of this process; removed when dropped.
#[derive(Debug)]
pub(super) struct Staging {
    path: PathBuf,
    /// Holds the folder open and knows how to remove it.
    cleanup: Cleanup,
    notes: UnboundedSender<Note>,
}

impl Staging {
    /// `<WINDIR>\Temp\savekeeper-<uuid>` for administrators and SYSTEM.
    pub(super) fn create(cleanup: &Cleanup, notes: UnboundedSender<Note>) -> Result<Self, Refusal> {
        let place = || -> io::Result<PathBuf> {
            let id = uuid::Builder::from_random_bytes(random()?).into_uuid();
            Ok(windows_dir()?.join("Temp").join(folder_name(id)))
        };
        Self::create_at(place().map_err(refused)?, ADMIN_ONLY, cleanup, notes)
    }

    /// Creates `path` with a security descriptor in one step; an existing folder is
    /// refused and left alone.
    pub(super) fn create_at(
        path: PathBuf,
        sddl: &str,
        cleanup: &Cleanup,
        notes: UnboundedSender<Note>,
    ) -> Result<Self, Refusal> {
        create_dir_with(&path, sddl).map_err(refused)?;
        cleanup.set_staging(&path);
        // From here on `Drop` removes the folder.
        let staging = Self {
            path,
            cleanup: cleanup.clone(),
            notes,
        };
        cleanup.hold_staging(open_own_dir(&staging.path).map_err(refused)?);
        Ok(staging)
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn cleanup(&self) -> &Cleanup {
        &self.cleanup
    }

    /// Number of folders: `pnputil` makes one per driver package.
    pub(super) fn count_dirs(&self) -> usize {
        std::fs::read_dir(to_extended(&self.path)).map_or(0, |entries| {
            entries
                .flatten()
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .count()
        })
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if let Err(e) = self.cleanup.remove_staging() {
            let text = format!("the staging folder is left behind: {}", describe(&e));
            // Without a listener there is no log either.
            let _ = self.notes.send(Note::Log(text));
        }
    }
}

fn refused(error: io::Error) -> Refusal {
    Refusal::Staging(describe(&error))
}

fn folder_name(id: Uuid) -> String {
    format!("savekeeper-{id}")
}

/// Why a copy ended early. The files copied so far stay: the backup marks them.
#[derive(Debug)]
pub(super) enum CopyError {
    Stopped,
    Failed(String),
}

impl From<io::Error> for CopyError {
    fn from(error: io::Error) -> Self {
        Self::Failed(describe(&error))
    }
}

impl From<Refusal> for CopyError {
    fn from(refusal: Refusal) -> Self {
        Self::Failed(refusal.to_string())
    }
}

/// Copies everything in `from` to the checked and held folder `to` with the rights of
/// `caller`. Returns the new files, sorted. `on_step` gets the destination before every
/// file and after every piece of it.
pub(super) fn copy_as(
    caller: &Caller,
    from: &Path,
    to: &Path,
    stop: &CancellationToken,
    on_step: &mut dyn FnMut(&Path),
) -> Result<Vec<PathBuf>, CopyError> {
    let mut copy = Copy {
        caller,
        stop,
        on_step,
        files: Vec::new(),
        buf: vec![0; CHUNK],
    };
    copy.folder(from, to, 0)?;
    copy.files.sort();
    Ok(copy.files)
}

struct Copy<'a> {
    caller: &'a Caller,
    stop: &'a CancellationToken,
    on_step: &'a mut dyn FnMut(&Path),
    files: Vec<PathBuf>,
    buf: Vec<u8>,
}

impl Copy<'_> {
    /// `to` exists and is held by the caller of this function.
    fn folder(&mut self, from: &Path, to: &Path, depth: usize) -> Result<(), CopyError> {
        if depth > MAX_DEPTH {
            return Err(CopyError::Failed("too many nested folders".to_owned()));
        }
        for entry in std::fs::read_dir(to_extended(from))? {
            self.check_stop()?;
            let entry = entry?;
            let name = entry.file_name();
            if eq_ci(Path::new(&name), Path::new(MARKER)) {
                return Err(CopyError::Failed("a reserved file name".to_owned()));
            }
            let (source, target) = (from.join(&name), to.join(&name));
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                return Err(CopyError::Failed("a link in the staging folder".to_owned()));
            } else if kind.is_dir() {
                let _dir = new_dir(self.caller, &target)?;
                let _marker = create_marker(self.caller, &target)?;
                self.folder(&source, &target, depth + 1)?;
            } else {
                self.file(&source, target)?;
            }
        }
        Ok(())
    }

    fn file(&mut self, source: &Path, target: PathBuf) -> Result<(), CopyError> {
        (self.on_step)(&target);
        let mut reader = open_own_file(source)?;
        let mut writer = create_new_file(self.caller, &target)?;
        loop {
            self.check_stop()?;
            let read = reader.read(&mut self.buf)?;
            if read == 0 {
                break;
            }
            writer.write_all(&self.buf[..read])?;
            (self.on_step)(&target);
        }
        self.files.push(target);
        Ok(())
    }

    fn check_stop(&self) -> Result<(), CopyError> {
        if self.stop.is_cancelled() {
            Err(CopyError::Stopped)
        } else {
            Ok(())
        }
    }
}
