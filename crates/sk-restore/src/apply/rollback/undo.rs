//! Undoes one record of the journal (SPEC-13 §4.3, FR-13-19).
//!
//! The journal is only a hint. It lies in the data folder, where it may be damaged or changed,
//! so everything it says is checked: a file goes away only if its content is the restored one,
//! and only where a restore may write; old files come only from the folder for old files.

use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};

use sk_core::fs::{cloud_state, set_attributes, CloudState};
use sk_core::path::{starts_with_ci, to_extended};

use super::super::journal::{JournalAction, JournalRecord, JournalStatus};
use super::super::moves::{attributes, FileLook, Mover};
use super::super::old_files::{is_copy_of, is_in_old_files, plain};
use super::super::report::RestoreErrorCode as Code;
use super::super::retry::{code_of, is_locked, retry};
use super::held::{hold, Hold};
use super::marks::Mark;
use super::Rollback;
use crate::mapping::Spot;
use crate::plan::claims::key;
use crate::plan::folders::{examine, Existing};
use crate::plan::hash::parse;
use crate::plan::BlockReason;

/// Why a record is not undone.
pub(super) enum Halt {
    /// The user stopped the rollback; nothing of this record has changed.
    Cancelled,
    /// Another program holds this file.
    Locked(PathBuf, String),
    Failed(Code, String),
}

impl From<io::Error> for Halt {
    fn from(e: io::Error) -> Self {
        Self::Failed(code_of(&e), e.to_string())
    }
}

/// What became of a record.
pub(super) enum Undone {
    Restored,
    Deleted,
    /// There was nothing to undo.
    Nothing,
    /// This file has changed, or is in the way, and stays.
    Kept(PathBuf),
    /// A folder that is not empty. Another rollback may find it empty.
    Stays,
}

/// What is at the place of a restored file.
enum Found {
    Missing,
    /// Not the restored content.
    Other,
    /// The restored content; nobody can change it while the file is open.
    Restored(File),
}

impl Rollback<'_> {
    pub(super) fn undo_file(&mut self, n: usize, record: &JournalRecord) -> Result<Undone, Halt> {
        let (spot, file) = self.place(&record.target)?;
        // While the temporary file exists, the content has not got to its place: what is
        // there is not restored.
        let temp = match record.status {
            JournalStatus::Pending => self.leftover(record, &spot)?,
            JournalStatus::Done | JournalStatus::Failed => None,
        };
        let is_written = temp.is_none();
        let undone = match record.action {
            JournalAction::Overwrite => self.undo_replaced(n, record, &spot, &file, is_written)?,
            _ if is_written => self.undo_created(record, &file)?,
            _ => Undone::Nothing,
        };
        // If this fails, the record stays open: the next rollback knows by its mark that the old
        // file is back.
        if let Some(temp) = temp {
            let held = self.hold(&temp, Hold::Content)?;
            let meta = held.metadata()?;
            // A crash may leave a part of the content.
            if meta.is_file() && record.size.is_some_and(|size| meta.len() <= size) {
                self.remove(held, &temp)?;
            }
        }
        Ok(undone)
    }

    fn undo_created(&mut self, record: &JournalRecord, file: &Path) -> Result<Undone, Halt> {
        Ok(match self.find(record, file)? {
            Found::Missing => Undone::Nothing,
            Found::Other => Undone::Kept(plain(file)),
            Found::Restored(held) => {
                self.remove(held, file)?;
                Undone::Deleted
            }
        })
    }

    /// Puts the old file back instead of the restored one. At every moment it is in the folder
    /// for old files or in its own one.
    fn undo_replaced(
        &mut self,
        n: usize,
        record: &JournalRecord,
        spot: &Spot,
        file: &Path,
        is_written: bool,
    ) -> Result<Undone, Halt> {
        let Some(copy) = &record.backup_copy else {
            // The restore did not get as far as to touch the old file.
            return match record.status {
                JournalStatus::Pending => Ok(Undone::Nothing),
                _ => Err(not_ours("the record has no path of the old file")),
            };
        };
        let Some((copy, _held)) = self.old_file(copy, &record.target)? else {
            return self.undo_without_old(n, record, file, is_written);
        };
        let found = match self.find(record, file)? {
            Found::Restored(_) | Found::Other if !is_written => Found::Other,
            found => found,
        };
        // The old file returns under the name it had: `file` may be another one in case, or
        // a short name.
        let folder = spot.folder();
        let old = folder.join(copy.file_name().unwrap_or(OsStr::new("")));
        let is_free = match &found {
            Found::Other => return Ok(Undone::Kept(plain(file))),
            Found::Missing => examine(&old) == Existing::Missing,
            Found::Restored(_) => {
                examine(&old) == Existing::Missing
                    || key(&self.guard.real_now(&old)?) == key(&self.guard.real_now(file)?)
            }
        };
        if !is_free {
            return Ok(Undone::Kept(plain(&old)));
        }
        let look = FileLook::of(&copy);
        self.marks.add(n, Mark::Returning);
        let is_removed = matches!(found, Found::Restored(_));
        match found {
            Found::Restored(held) => self.remove(held, file)?,
            _ => create_missing(spot)?,
        }
        // Where Windows cannot free a name at once (FAT), the deleted file has it as long as
        // somebody reads it. That is worth another attempt, unlike the file of somebody else.
        let is_ours = |meta: &Metadata| meta.is_file() && record.size == Some(meta.len());
        let rename = |from: &Path, to: &Path| match (self.tools.rename)(from, to) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                Err(match is_removed && self.is_going(to, &is_ours) {
                    true => ErrorKind::PermissionDenied.into(),
                    false => e,
                })
            }
            result => result,
        };
        let mover = Mover {
            guard: &self.guard,
            rename: &rename,
            retry_locked: &self.ctx.retry_locked,
        };
        match mover.rename_waiting(&copy, &old) {
            Ok(()) => {
                look.put_back(&old);
                Ok(Undone::Restored)
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(Undone::Kept(plain(&old))),
            Err(e) => {
                let copy = plain(&copy);
                let message = format!("{e}; the old file is {}", copy.display());
                Err(Halt::Failed(Code::OldFileMoved, message))
            }
        }
    }

    /// The old file is not in the folder for old files.
    fn undo_without_old(
        &mut self,
        n: usize,
        record: &JournalRecord,
        file: &Path,
        is_written: bool,
    ) -> Result<Undone, Halt> {
        let is_pending = record.status == JournalStatus::Pending;
        let is_returned = self.marks.get(n) == Some(Mark::Returning);
        if !is_written {
            return Ok(match is_returned {
                true => Undone::Restored,
                false => Undone::Nothing,
            });
        }
        let found = self.find(record, file)?;
        match found {
            Found::Missing | Found::Other if is_returned => Ok(Undone::Restored),
            // It was never moved away.
            Found::Missing | Found::Other if is_pending => Ok(Undone::Nothing),
            Found::Other => Ok(Undone::Kept(plain(file))),
            // Without it the user would have neither.
            Found::Missing | Found::Restored(_) => {
                Err(Halt::Failed(Code::OldFileMissing, String::new()))
            }
        }
    }

    /// Opens the old file at `copy`, so that nobody can keep it from being moved. `None` if it
    /// is not there.
    fn old_file(&self, copy: &Path, target: &Path) -> Result<Option<(PathBuf, File)>, Halt> {
        let folder = target.parent().unwrap_or(target);
        if !is_copy_of(copy, folder) {
            return Err(not_ours("the old file is not in the folder for old files"));
        }
        let look = |folder: &Path, name: &OsStr| self.guard.look_old_file(folder, name);
        let (_, copy) = self.place_by(copy, &look)?;
        match examine(&copy) {
            Existing::Missing => return Ok(None),
            Existing::File { .. } => {}
            Existing::Folder | Existing::Link { .. } => {
                return Err(not_ours("the old file is not a file"));
            }
        }
        let held = self.hold(&copy, Hold::Move)?;
        Ok(Some((copy, held)))
    }

    /// Deletes a folder that the restore has created, if it is empty.
    pub(super) fn undo_folder(&self, record: &JournalRecord) -> Result<Undone, Halt> {
        // Never deleted by the program.
        if is_in_old_files(&record.target) {
            return Ok(Undone::Stays);
        }
        let (_, folder) = self.place(&record.target)?;
        match examine(&folder) {
            Existing::Missing => return Ok(Undone::Nothing),
            Existing::Folder => {}
            Existing::File { .. } | Existing::Link { .. } => return Ok(Undone::Stays),
        }
        if key(&self.guard.real_now(&folder)?) != key(&folder) {
            return Ok(Undone::Stays);
        }
        let ctx = self.ctx;
        let is_going = |e: &io::Error| e.kind() == ErrorKind::PermissionDenied;
        let is_empty = || self.is_empty(&folder);
        let is_empty = retry(&ctx.retry_locked, Some(&ctx.cancel), is_going, is_empty);
        if !is_empty.ok_or(Halt::Cancelled)?? {
            return Ok(Undone::Stays);
        }
        let held = self.hold(&folder, Hold::Folder)?;
        let kind = held.metadata()?.file_type();
        if kind.is_symlink() || !kind.is_dir() {
            return Ok(Undone::Stays);
        }
        match self.remove(held, &folder) {
            Ok(()) => Ok(Undone::Deleted),
            // Something has just got there.
            Err(e) if e.kind() == ErrorKind::DirectoryNotEmpty => Ok(Undone::Stays),
            Err(e) => Err(e.into()),
        }
    }

    /// Whether `folder` has nothing in it. If all that is there is deleted by this rollback, but
    /// still read by somebody, that is an error: soon it will be empty.
    fn is_empty(&self, folder: &Path) -> io::Result<bool> {
        let mut is_going = false;
        for item in fs::read_dir(to_extended(folder))? {
            let path = folder.join(item?.file_name());
            if !self.is_going(&path, &|meta| self.has_deleted(&path, meta)) {
                return Ok(false);
            }
            is_going = true;
        }
        match is_going {
            true => Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "a deleted file in it is still in use",
            )),
            false => Ok(true),
        }
    }

    /// Whether what is at `path` is deleted and only waits until its last reader closes it. It
    /// can be listed then, but not opened, not even to ask for its path. A file on which the
    /// user has no rights looks the same, so `is_ours` tells whether it is one that the rollback
    /// has deleted. A link is never one.
    fn is_going(&self, path: &Path, is_ours: &dyn Fn(&Metadata) -> bool) -> bool {
        let real = self.guard.real_now(path);
        if !real
            .is_err_and(|e| matches!(e.kind(), ErrorKind::PermissionDenied | ErrorKind::NotFound))
        {
            return false;
        }
        match fs::symlink_metadata(to_extended(path)) {
            Ok(meta) => !meta.file_type().is_symlink() && is_ours(&meta),
            // It has just gone.
            Err(e) => e.kind() == ErrorKind::NotFound,
        }
    }

    /// Whether this or an earlier rollback of the restore has deleted a file or folder like
    /// `meta` at `path`.
    fn has_deleted(&self, path: &Path, meta: &Metadata) -> bool {
        let path = key(path);
        let is_here = |other: &Path| key(&to_extended(other)) == path;
        let mut records = self.log.records.iter().enumerate();
        records.any(|(n, record)| match self.marks.get(n) {
            Some(Mark::Deleted) if is_here(&record.target) => match record.action {
                JournalAction::CreateDir => meta.is_dir(),
                _ => meta.is_file() && record.size == Some(meta.len()),
            },
            // The temporary file of a crash goes before the mark is written.
            Some(mark) if mark.is_final() && record.status == JournalStatus::Pending => {
                record.temp.as_deref().is_some_and(is_here)
                    && meta.is_file()
                    && record.size.is_some_and(|size| meta.len() <= size)
            }
            _ => false,
        })
    }

    /// Where `path` from the journal is, if a restore may write there and its folder is still
    /// the real one. The names in [`Spot::missing`] do not exist.
    fn place(&self, path: &Path) -> Result<(Spot, PathBuf), Halt> {
        self.place_by(path, &|folder, name| self.guard.look(folder, Some(name)))
    }

    fn place_by(
        &self,
        path: &Path,
        look: &dyn Fn(&Path, &OsStr) -> Result<Spot, BlockReason>,
    ) -> Result<(Spot, PathBuf), Halt> {
        let extended = to_extended(path);
        let (Some(folder), Some(name)) = (extended.parent(), extended.file_name()) else {
            return Err(not_ours("the path has no name"));
        };
        // A stream of a file is not a file.
        let is_stream = cfg!(windows) && name.to_string_lossy().contains(':');
        if !path.is_absolute() || is_stream {
            return Err(not_ours("the path is not one that a restore writes"));
        }
        let spot = look(folder, name);
        let spot = spot.map_err(|reason| Halt::Failed(reason.into(), String::new()))?;
        let real = spot.folder();
        if key(&real) != key(folder) {
            let message = "its folder is another one now".to_owned();
            return Err(Halt::Failed(Code::InvalidPath, message));
        }
        let file = real.join(name);
        if starts_with_ci(&file, &self.own) {
            return Err(Halt::Failed(Code::ProtectedLocation, String::new()));
        }
        Ok((spot, file))
    }

    /// The temporary file of an unfinished record, if it is still there.
    fn leftover(&self, record: &JournalRecord, spot: &Spot) -> Result<Option<PathBuf>, Halt> {
        let Some(temp) = &record.temp else {
            return Ok(None);
        };
        let name = temp.file_name().unwrap_or(OsStr::new(""));
        let text = name.to_string_lossy();
        let number = text.rsplit_once(".sk-tmp").map(|(_, number)| number);
        let is_ours = number.is_some_and(|number| number.bytes().all(|b| b.is_ascii_digit()));
        let folder = record.target.parent();
        if !is_ours || temp.parent() != folder {
            return Err(not_ours("the temporary file is not one of the restore"));
        }
        let temp = spot.folder().join(name);
        Ok(match examine(&temp) {
            Existing::File { .. } => Some(temp),
            Existing::Missing | Existing::Folder | Existing::Link { .. } => None,
        })
    }

    /// Compares what is at `file` with the restored content.
    fn find(&mut self, record: &JournalRecord, file: &Path) -> Result<Found, Halt> {
        let hash = parse(record.blake3.as_deref());
        let (Some(size), Some(expected)) = (record.size, hash) else {
            return Err(not_ours("the record has no hash of the restored file"));
        };
        match examine(file) {
            Existing::Missing => return Ok(Found::Missing),
            Existing::Folder | Existing::Link { .. } => return Ok(Found::Other),
            Existing::File { size: now, .. } if now.is_some_and(|now| now != size) => {
                return Ok(Found::Other);
            }
            Existing::File { .. } => {}
        }
        // It may be the short name of another file.
        if key(&self.guard.real_now(file)?) != key(file) {
            return Ok(Found::Other);
        }
        if cloud_state(file)? == CloudState::CloudOnly {
            return Err(Halt::Failed(Code::CloudOnly, String::new()));
        }
        let mut held = self.hold(file, Hold::Content)?;
        let meta = held.metadata()?;
        if !meta.is_file() || meta.len() != size {
            return Ok(Found::Other);
        }
        let progress = &mut self.progress;
        let content = &mut Counted {
            content: &mut held,
            done: 0,
            progress: &mut |bytes| progress.in_file(&record.target, bytes),
        };
        let hash = self.hasher.hash(content, size);
        // The only error.
        let hash = hash.map_err(|_| Halt::Cancelled)??;
        Ok(match hash == Some(expected) {
            true => Found::Restored(held),
            false => Found::Other,
        })
    }

    /// Opens a file; waits if another program holds it.
    fn hold(&self, path: &Path, how: Hold) -> Result<File, Halt> {
        let ctx = self.ctx;
        let held = retry(&ctx.retry_locked, Some(&ctx.cancel), is_locked, || {
            hold(path, how)
        });
        match held {
            None => Err(Halt::Cancelled),
            Some(Err(e)) if is_locked(&e) => Err(Halt::Locked(plain(path), e.to_string())),
            Some(held) => Ok(held?),
        }
    }

    /// Deletes the file or empty folder `held`, which was opened at `path`.
    fn remove(&self, held: File, path: &Path) -> io::Result<()> {
        const READ_ONLY: u32 = 0x1;
        // The folders above cannot be renamed while it is open, but one of them may have been
        // a link when it was opened.
        let folder = path.parent().unwrap_or(path);
        if self.guard.real_now(folder)? != *folder {
            return Err(io::Error::other("its folder is another one now"));
        }
        let attributes = attributes(&held.metadata()?);
        let is_read_only = attributes & READ_ONLY != 0;
        if is_read_only {
            set_attributes(path, attributes & !READ_ONLY)?;
        }
        let removed = (self.tools.remove)(&held, path);
        if removed.is_err() && is_read_only {
            let _ = set_attributes(path, attributes);
        }
        removed
    }
}

/// Creates the folders of `spot` that the user has deleted.
fn create_missing(spot: &Spot) -> io::Result<()> {
    let mut folder = spot.base.clone();
    for name in &spot.missing {
        folder.push(name);
        match fs::create_dir(to_extended(&folder)) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// The journal says something that a restore does not write.
fn not_ours(message: &str) -> Halt {
    Halt::Failed(Code::JournalFailed, message.to_owned())
}

/// Reports how much of a file is read.
struct Counted<'a> {
    content: &'a mut File,
    done: u64,
    progress: &'a mut dyn FnMut(u64),
}

impl Read for Counted<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.content.read(buffer)?;
        self.done += read as u64;
        (self.progress)(self.done);
        Ok(read)
    }
}
