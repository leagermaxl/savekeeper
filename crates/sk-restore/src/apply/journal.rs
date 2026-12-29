//! The journal of a restore, `restores/<restore_id>.jsonl` (SPEC-13 §4.3, §4.6).
//!
//! It tells after a crash what may have happened to every file. So a record is written, with
//! the status `pending`, before anything changes. After a power loss only the records about
//! replaced files are sure to be there: the last ones about new files may be lost. A line with an `action` is a whole record
//! and replaces an earlier one with the same `n`; a line without it only changes the status.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sk_core::model::FindingId;
use sk_core::path::to_extended;
use uuid::Uuid;

use super::report::{RestoreErrorCode, RestoreReport};
use crate::RestoreError;

/// Folder of the journals in the data folder.
pub(crate) const RESTORES: &str = "restores";

/// What a restore did with one file or folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct JournalRecord {
    /// What is done.
    pub action: JournalAction,
    /// How far it got.
    pub status: JournalStatus,
    /// The finding; `None` for a folder that only had to exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding_id: Option<FindingId>,
    /// `archive_path` of the file or empty folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// Absolute path of the file, with the name it gets. A real path, without links. Of a
    /// registry key: `HKEY_CURRENT_USER\Software\…`. See also [`JournalAction`].
    pub target: PathBuf,
    /// The temporary file next to it. While the record is `pending` it may still exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp: Option<PathBuf>,
    /// Where the replaced file is moved to. Its name is the one the file really had: `target`
    /// may differ from it in case, or be its short name (`LONGNA~1.TXT`). So a rollback moves
    /// it into the folder of `target` under the name it has here. While the record is `pending` it may be at either
    /// path; without this field it was not touched.
    ///
    /// Of a registry key: the `.reg` file with its values before the restore, relative to the
    /// data folder. Without this field there was no such key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_copy: Option<PathBuf>,
    /// BLAKE3 of the file `backup_copy`; only for registry keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_blake3: Option<String>,
    /// Size of the restored content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// BLAKE3 of the restored content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<RestoreErrorCode>,
}

/// What a [`JournalRecord`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalAction {
    /// A new folder.
    CreateDir,
    /// A new file.
    Create,
    /// A new file instead of an existing one.
    Overwrite,
    /// A new file under another name than the saved one.
    Rename,
    /// Values of a registry key are set. `size` and `blake3` are those of the imported `.reg`
    /// file, `<number of the record>.restored.reg` in `restores/<restore_id>/registry`.
    ImportRegistry,
    /// A program was installed with winget; `target` is the identifier of its package. A
    /// rollback leaves it, as the two below.
    InstallProgram,
    /// A Wi-Fi network was added; `target` is its name.
    AddWifi,
    /// Drivers were given to Windows.
    InstallDrivers,
    /// Another file is there and stays.
    Skip,
    /// The same content was there.
    Identical,
    /// It cannot be restored, nothing was tried.
    Fail,
}

/// How far a [`JournalRecord`] got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalStatus {
    /// It was started, and its end is not known: look at the disk.
    Pending,
    /// Done.
    Done,
    /// Not done, and everything is as before.
    Failed,
}

/// Number of a record.
pub(super) type RecordId = u64;

#[derive(Serialize)]
struct FullLine<'a> {
    n: RecordId,
    #[serde(flatten)]
    record: &'a JournalRecord,
}

#[derive(Serialize)]
struct StatusLine {
    n: RecordId,
    status: JournalStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<RestoreErrorCode>,
}

#[derive(Deserialize)]
struct Line {
    n: RecordId,
    status: JournalStatus,
    #[serde(default)]
    code: Option<RestoreErrorCode>,
    /// Only a whole record has it.
    #[serde(default)]
    action: Option<JournalAction>,
}

/// Where the lines of a journal go; tests have one that fails.
pub(super) trait Lines: Send {
    /// Adds a line with its end. It gets to the OS at once, so a crash of the program loses
    /// none.
    fn write(&mut self, line: &[u8]) -> io::Result<()>;
    /// Waits until all lines are on the disk.
    fn sync(&self) -> io::Result<()>;
}

impl Lines for File {
    fn write(&mut self, line: &[u8]) -> io::Result<()> {
        self.write_all(line)
    }

    fn sync(&self) -> io::Result<()> {
        self.sync_data()
    }
}

/// Creates the file of a journal; there must be none with this name.
pub(super) fn create_file(path: &Path) -> io::Result<Box<dyn Lines>> {
    let mut options = OpenOptions::new();
    let options = options.append(true).create_new(true);
    Ok(Box::new(options.open(to_extended(path))?))
}

/// A journal that takes no lines.
struct Closed;

impl Lines for Closed {
    fn write(&mut self, _: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn sync(&self) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

/// Writes the journal.
pub(super) struct Journal {
    lines: Box<dyn Lines>,
    next: RecordId,
}

impl Journal {
    pub fn new(lines: Box<dyn Lines>) -> Self {
        Self { lines, next: 1 }
    }

    /// Stands in for the journal while a step owns it.
    pub fn closed() -> Self {
        Self::new(Box::new(Closed))
    }

    /// The number that the next record gets; the first one is 1, and none is left out.
    pub fn next_id(&self) -> RecordId {
        self.next
    }

    /// Adds a record.
    pub fn add(&mut self, record: &JournalRecord) -> io::Result<RecordId> {
        let n = self.next;
        self.next += 1;
        self.replace(n, record)?;
        Ok(n)
    }

    /// Writes the record `n` anew.
    pub fn replace(&mut self, n: RecordId, record: &JournalRecord) -> io::Result<()> {
        self.write(&FullLine { n, record })
    }

    /// Notes that what the record `n` announced is done.
    pub fn done(&mut self, n: RecordId) -> io::Result<()> {
        let status = JournalStatus::Done;
        self.write(&StatusLine {
            n,
            status,
            code: None,
        })
    }

    /// Notes that nothing changed. No `code`: the restore was stopped, or the file did not
    /// have to be written any more.
    pub fn failed(&mut self, n: RecordId, code: Option<RestoreErrorCode>) -> io::Result<()> {
        let status = JournalStatus::Failed;
        self.write(&StatusLine { n, status, code })
    }

    fn write(&mut self, line: &impl Serialize) -> io::Result<()> {
        let mut line = serde_json::to_vec(line)?;
        line.push(b'\n');
        self.lines.write(&line)
    }

    /// Waits until the journal is on the disk, in case the computer loses power.
    pub fn sync(&self) -> io::Result<()> {
        self.lines.sync()
    }
}

/// A restore of the past, for the rollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreLog {
    /// The report; after a crash its status is still `running`.
    pub report: RestoreReport,
    /// What was done, in this order.
    pub records: Vec<JournalRecord>,
}

impl RestoreLog {
    /// Reads the restore `id` from the data folder.
    pub fn read(data_dir: &Path, id: Uuid) -> Result<Self, RestoreError> {
        let dir = data_dir.join(RESTORES);
        let path = dir.join(format!("{id}.json"));
        let report = fs::read(to_extended(&path))
            .and_then(|json| Ok(serde_json::from_slice(&json)?))
            .map_err(|source| RestoreError::Journal { path, source })?;
        let path = dir.join(format!("{id}.jsonl"));
        let records = File::open(to_extended(&path))
            .and_then(|file| read_records(BufReader::new(file)))
            .map_err(|source| RestoreError::Journal { path, source })?;
        Ok(Self { report, records })
    }
}

fn read_records(mut journal: impl BufRead) -> io::Result<Vec<JournalRecord>> {
    let mut records: BTreeMap<RecordId, JournalRecord> = BTreeMap::new();
    let mut line = Vec::new();
    loop {
        line.clear();
        journal.read_until(b'\n', &mut line)?;
        // The program may have ended in the middle of the last line: nothing followed it, so
        // what it announces has not happened.
        if line.last() != Some(&b'\n') {
            return Ok(records.into_values().collect());
        }
        let parsed: Line = serde_json::from_slice(&line)?;
        if parsed.action.is_some() {
            records.insert(parsed.n, serde_json::from_slice(&line)?);
        } else if let Some(record) = records.get_mut(&parsed.n) {
            record.status = parsed.status;
            record.code = parsed.code;
        }
    }
}
