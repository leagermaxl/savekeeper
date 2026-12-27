//! Writes one file or folder (SPEC-13 §4.3).

use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;

use sk_backup::{EntryKind, ManifestEntry};
use sk_core::fs::{cloud_state, set_attributes, CloudState};
use sk_core::path::to_extended;

use super::files::{record, Draft, FilePhase, Stop, Written};
use super::journal::{JournalAction, JournalRecord, JournalStatus, RecordId};
use super::old_files::plain;
use super::report::RestoreErrorCode;
use super::retry::{code_of, is_locked, retry};
use super::temp::{
    attributes, copy, open_for_times, set_metadata, set_metadata_again, CopyError, TempFile,
};
use crate::mapping::Spot;
use crate::plan::claims::key;
use crate::plan::decide::content;
use crate::plan::folders::{examine, Existing};
use crate::plan::hash::parse;
use crate::RestoreError;

impl FilePhase<'_> {
    /// Writes `entry` to `real`, a real path in the folder `spot`, where `existing` was seen.
    pub(super) fn write(
        &mut self,
        entry: &ManifestEntry,
        action: JournalAction,
        spot: &Spot,
        real: &Path,
        existing: Existing,
        draft: &mut Draft,
    ) -> Result<Written, Stop> {
        if entry.kind == EntryKind::Dir {
            return self.write_dir(entry, action, spot, real);
        }
        if parse(entry.blake3.as_deref()).is_none() {
            let message = "the backup has no hash of the file";
            return Ok(Written::Failed(
                RestoreErrorCode::Corrupted,
                message.to_owned(),
            ));
        }
        if let Some(ended) = self.create_folders(spot)? {
            return Ok(ended);
        }
        let folder = spot.folder();
        if let Some(ended) = self.check_folder(&folder) {
            return Ok(ended);
        }
        // Something has changed since the content was copied: maybe also the folder.
        let is_usable = |temp: &TempFile| {
            temp.path().parent() == Some(&*folder)
                && (draft.is_synced || action != JournalAction::Overwrite)
        };
        if !draft.temp.as_ref().is_some_and(is_usable) {
            let is_removed = draft.temp.take().is_none_or(TempFile::remove);
            if !is_removed {
                // Its record stays `pending`, because it has the path.
                draft.record = None;
            }
        }
        let mut record = record(entry, action, JournalStatus::Pending, real);
        record.size = Some(entry.size);
        record.blake3.clone_from(&entry.blake3);
        if let Some(ended) = self.prepare(entry, &folder, real, &mut record, draft)? {
            return Ok(ended);
        }
        // Both are set by `prepare`.
        let (Some(n), Some(temp)) = (draft.record, &draft.temp) else {
            return Ok(Written::Changed);
        };
        let temp = temp.path().to_path_buf();
        // Copying may have taken long.
        if let Some(ended) = self.check_folder(&folder) {
            return Ok(ended);
        }
        let ended = match action {
            JournalAction::Overwrite => self.swap(n, record, &temp, real, &folder, existing)?,
            _ => self.put(&temp, real, &folder),
        };
        if !matches!(ended, Written::Done) {
            return Ok(ended);
        }
        if let Some(temp) = draft.temp.take() {
            temp.moved();
        }
        draft.record = None;
        self.written.insert(key(real), content(entry));
        let counts = &mut self.outcome.counts;
        match action {
            JournalAction::Overwrite => counts.overwritten += 1,
            JournalAction::Rename => counts.renamed += 1,
            _ => counts.created += 1,
        }
        counts.written_bytes += entry.size;
        let is_replaced = action == JournalAction::Overwrite;
        if draft.has_metadata && set_metadata_again(real, entry, is_replaced).is_err() {
            draft.has_metadata = false;
        }
        counts.without_metadata += u64::from(!draft.has_metadata);
        self.progress.file_done(entry);
        self.journal.done(n).map_err(Stop::Journal)?;
        Ok(Written::Done)
    }

    /// Whether `folder` is still a real path. If it became a link, the file would get to
    /// another place than the one that was checked.
    fn check_folder(&self, folder: &Path) -> Option<Written> {
        match self.guard.real_now(folder) {
            Ok(real) if real == *folder => None,
            Ok(_) => Some(Written::Changed),
            Err(e) if e.kind() == ErrorKind::NotFound => Some(Written::Changed),
            Err(e) => Some(failed(&e)),
        }
    }

    /// Writes the content to a temporary file and checks it, unless `draft` has it already.
    /// The record is in the journal before the file exists. `None` if all is well.
    fn prepare(
        &mut self,
        entry: &ManifestEntry,
        folder: &Path,
        real: &Path,
        record: &mut JournalRecord,
        draft: &mut Draft,
    ) -> Result<Option<Written>, Stop> {
        let is_ready = draft.temp.is_some();
        let path = match &draft.temp {
            Some(temp) => temp.path().to_path_buf(),
            None => {
                let name = real.file_name().unwrap_or(OsStr::new(""));
                match TempFile::free_path(folder, name, &self.short_name) {
                    Ok(path) => path,
                    Err(e) => return Ok(Some(failed(&e))),
                }
            }
        };
        record.temp = Some(plain(&path));
        match draft.record {
            Some(n) => self.journal.replace(n, record).map_err(Stop::Journal)?,
            None => draft.record = Some(self.journal.add(record).map_err(Stop::Journal)?),
        }
        if is_ready {
            return Ok(None);
        }
        let (temp, mut file) = match TempFile::create(path) {
            Ok(created) => created,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(Some(Written::Changed)),
            Err(e) => return Ok(Some(self.write_failed(folder, &e))),
        };
        // From here on it is removed whatever happens.
        let temp = draft.temp.insert(temp);
        let (size, hash) = (entry.size, parse(entry.blake3.as_deref()));
        let Some(hash) = hash else {
            return Ok(Some(Written::Changed));
        };
        let progress = &mut self.progress;
        let cancel = &self.ctx.cancel;
        let write = self.tools.write;
        let copied = self.backup.read_file(&entry.archive_path, |content| {
            let progress = &mut |bytes| progress.in_file(entry, bytes);
            let write = &mut |bytes: &[u8]| write(&mut file, bytes);
            copy(content, write, size, hash, cancel, progress)
        });
        let (code, message) = match copied {
            Ok(Ok(())) => {
                draft.has_metadata = set_metadata(temp.path(), &file, entry).is_ok();
                // The old file goes away for this one, so it must not be lost with the power.
                // A new file replaces nothing: it is not worth the time (§4.3).
                draft.is_synced = record.action == JournalAction::Overwrite;
                let synced = match draft.is_synced {
                    true => file.sync_all(),
                    false => Ok(()),
                };
                return Ok(synced.err().map(|e| self.write_failed(folder, &e)));
            }
            Ok(Err(CopyError::Cancelled)) => return Err(Stop::Cancelled),
            Ok(Err(CopyError::Write(e))) => return Ok(Some(self.write_failed(folder, &e))),
            Ok(Err(CopyError::Corrupted)) => (RestoreErrorCode::Corrupted, String::new()),
            Ok(Err(CopyError::Read(e))) => (RestoreErrorCode::Corrupted, e.to_string()),
            Err(RestoreError::MissingInArchive { .. }) => {
                (RestoreErrorCode::MissingInArchive, String::new())
            }
            Err(e) => (RestoreErrorCode::Corrupted, e.to_string()),
        };
        // Without the drive every file would look damaged.
        fs::metadata(to_extended(self.backup.path())).map_err(Stop::Backup)?;
        Ok(Some(Written::Failed(code, message)))
    }

    /// An error of the disk that gets the file.
    fn write_failed(&mut self, folder: &Path, e: &io::Error) -> Written {
        let failed = failed(e);
        if matches!(
            failed,
            Written::Failed(RestoreErrorCode::InsufficientSpace, _)
        ) {
            // Smaller files may fit, but half a program is of no use.
            let volume = (self.tools.volume_of)(folder);
            self.full.extend(volume.map(|volume| volume.root));
        }
        failed
    }

    /// Gives the temporary file its final name. Nothing is there, or it is not replaced.
    fn put(&mut self, temp: &Path, real: &Path, folder: &Path) -> Written {
        match self.rename_new_file(temp, real) {
            Ok(()) => Written::Done,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Written::Changed,
            Err(e) => match self.check_folder(folder) {
                Some(ended) => ended,
                None => self.write_failed(folder, &e),
            },
        }
    }

    /// Moves a file; neither path may have a link. That is checked before every attempt: a
    /// folder that became a link would lead the file to another place.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        for path in [from, to] {
            let folder = path.parent().unwrap_or(path);
            if self.guard.real_now(folder)? != *folder {
                return Err(io::Error::other("its folder is another one now"));
            }
        }
        (self.tools.rename)(from, to)
    }

    /// Virus scanners hold new files for a moment. This cannot be cancelled: the old file may
    /// be away.
    fn rename_new_file(&self, from: &Path, to: &Path) -> io::Result<()> {
        let is_temporary = |e: &io::Error| is_locked(e) || e.kind() == ErrorKind::PermissionDenied;
        let policy = &self.ctx.retry_locked;
        let rename = || self.rename(from, to);
        retry(policy, None, is_temporary, rename)
            .unwrap_or_else(|| Err(ErrorKind::Interrupted.into()))
    }

    /// Moves the old file away and puts the temporary one in its place. The journal is on the
    /// disk before, so the old file is always at its place or where the journal says.
    fn swap(
        &mut self,
        n: RecordId,
        mut record: JournalRecord,
        temp: &Path,
        real: &Path,
        folder: &Path,
        existing: Existing,
    ) -> Result<Written, Stop> {
        let not_saved =
            |message: String| Ok(Written::Failed(RestoreErrorCode::BackupCopyFailed, message));
        // To move it out of a cloud folder would download it.
        if matches!(cloud_state(real), Ok(CloudState::CloudOnly)) {
            return not_saved("the file is only in the cloud".to_owned());
        }
        // `real` has the name from the backup. The file may differ from it in case, or it is
        // the short name of the file, so the old one is moved under the name it really has.
        let old = match self.guard.real_now(real) {
            Ok(old) if old.parent() == Some(folder) => old,
            Ok(_) => return Ok(Written::Changed),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Written::Changed),
            Err(e) => return not_saved(e.to_string()),
        };
        let copy = match self.old_files.place(&old) {
            Ok(copy) => copy,
            Err(e) => return Ok(self.save_failed(folder, &e)),
        };
        if copy.to_str().is_none() {
            return not_saved("the path is not Unicode".to_owned());
        }
        record.backup_copy = Some(plain(&copy));
        self.journal.replace(n, &record).map_err(Stop::Journal)?;
        self.journal.sync().map_err(Stop::Journal)?;
        // The user may have saved something since the decision.
        if examine(real) != existing {
            return Ok(Written::Changed);
        }
        let ctx = self.ctx;
        let moved = retry(&ctx.retry_locked, Some(&ctx.cancel), is_locked, || {
            self.rename(&old, &copy)
        });
        match moved {
            None => return Err(Stop::Cancelled),
            Some(Ok(())) => {}
            Some(Err(e)) if e.kind() == ErrorKind::NotFound => return Ok(Written::Changed),
            Some(Err(e)) if is_locked(&e) => return Ok(failed(&e)),
            Some(Err(e)) => {
                let changed = self.check_folder(folder);
                return Ok(changed.unwrap_or_else(|| self.save_failed(folder, &e)));
            }
        }
        let Err(e) = self.rename_new_file(temp, real) else {
            return Ok(Written::Done);
        };
        match self.rename_new_file(&copy, &old) {
            Ok(()) => Ok(self.write_failed(folder, &e)),
            Err(back) => Ok(Written::OldFileMoved(format!(
                "{e}; {back}; the old file is {}",
                plain(&copy).display()
            ))),
        }
    }

    /// The old file could not be moved away, and it is still in `folder`.
    fn save_failed(&mut self, folder: &Path, e: &io::Error) -> Written {
        match self.write_failed(folder, e) {
            full @ Written::Failed(RestoreErrorCode::InsufficientSpace, _) => full,
            _ => Written::Failed(RestoreErrorCode::BackupCopyFailed, e.to_string()),
        }
    }

    /// Creates the folders of `spot` that do not exist. `None` if all is well.
    fn create_folders(&mut self, spot: &Spot) -> Result<Option<Written>, Stop> {
        let mut folder = spot.base.clone();
        for name in &spot.missing {
            folder.push(name);
            let record = JournalRecord {
                action: JournalAction::CreateDir,
                status: JournalStatus::Pending,
                finding_id: None,
                entry: None,
                target: plain(&folder),
                temp: None,
                backup_copy: None,
                size: None,
                blake3: None,
                code: None,
            };
            if let Some(ended) = self.create_folder(&folder, &record)? {
                return Ok(Some(ended));
            }
        }
        Ok(None)
    }

    fn create_folder(
        &mut self,
        folder: &Path,
        record: &JournalRecord,
    ) -> Result<Option<Written>, Stop> {
        let n = self.journal.add(record).map_err(Stop::Journal)?;
        let created = fs::create_dir(to_extended(folder));
        let journaled = match &created {
            Ok(()) => self.journal.done(n),
            Err(e) => self.journal.failed(n, Some(code_of(e))),
        };
        journaled.map_err(Stop::Journal)?;
        Ok(match created {
            Ok(()) => None,
            // A folder without access looks missing.
            Err(e)
                if e.kind() == ErrorKind::AlreadyExists && examine(folder) == Existing::Folder =>
            {
                let denied = self.guard.real_now(folder).err();
                denied.map(|e| failed(&e))
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Some(Written::Changed),
            Err(e) => Some(self.write_failed(folder.parent().unwrap_or(folder), &e)),
        })
    }

    /// Creates an empty folder.
    fn write_dir(
        &mut self,
        entry: &ManifestEntry,
        action: JournalAction,
        spot: &Spot,
        real: &Path,
    ) -> Result<Written, Stop> {
        if let Some(ended) = self.create_folders(spot)? {
            return Ok(ended);
        }
        if let Some(ended) = self.check_folder(&spot.folder()) {
            return Ok(ended);
        }
        let record = record(
            entry,
            JournalAction::CreateDir,
            JournalStatus::Pending,
            real,
        );
        if let Some(ended) = self.create_folder(real, &record)? {
            return Ok(ended);
        }
        self.written.insert(key(real), content(entry));
        let bits = attributes(&entry.attributes);
        let set = open_for_times(real)
            .and_then(|folder| super::temp::set_times(&folder, entry))
            // Nothing could be written into a read-only folder there.
            .and_then(|()| match cfg!(windows) {
                true => set_attributes(real, bits),
                false => Ok(()),
            });
        let counts = &mut self.outcome.counts;
        counts.without_metadata += u64::from(set.is_err());
        match action {
            JournalAction::Rename => counts.renamed += 1,
            _ => counts.created += 1,
        }
        self.progress.file_done(entry);
        Ok(Written::Done)
    }
}

fn failed(e: &io::Error) -> Written {
    Written::Failed(code_of(e), e.to_string())
}
