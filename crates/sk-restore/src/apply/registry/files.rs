//! `restores/<restore_id>/registry`: the `.reg` files of a restore.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sk_core::path::to_extended;
use uuid::Uuid;

use super::super::journal::{RecordId, RESTORES};
use super::super::SyncFile;

/// Largest file that is read back; a backup has no larger one, and here every byte is up to
/// eight.
const MAX_BYTES: u64 = 1 << 30;

/// Names of the files. They have the number of the record in the journal: identifiers of findings
/// come from the backup, and two of them could give one name.
pub(in crate::apply) struct RegFiles {
    dir: PathBuf,
    relative: PathBuf,
}

impl RegFiles {
    pub fn new(data_dir: &Path, restore: Uuid) -> Self {
        let relative = Path::new(RESTORES)
            .join(restore.to_string())
            .join("registry");
        Self {
            dir: data_dir.join(&relative),
            relative,
        }
    }

    pub fn create_dir(&self) -> io::Result<()> {
        fs::create_dir_all(to_extended(&self.dir))
    }

    /// The values that the restore was about to replace.
    pub fn old_values(&self, n: RecordId) -> PathBuf {
        self.dir.join(format!("{n}.old.reg"))
    }

    /// What the restore has imported.
    pub fn new_values(&self, n: RecordId) -> PathBuf {
        self.dir.join(format!("{n}.restored.reg"))
    }

    /// Writes what a rollback imports. Each attempt has its own file. The name is not longer than
    /// the one above, so `reg.exe` opens it as well.
    pub(super) fn write_undo(
        &self,
        n: RecordId,
        content: &[u8],
        sync: SyncFile<'_>,
    ) -> io::Result<(PathBuf, File)> {
        for attempt in 1..=9999 {
            let path = self.dir.join(format!("{n}.undo{attempt}.reg"));
            match write_new(&path, content, sync) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                result => return result.map(|file| (path, file)),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    /// The path for the journal: the data folder may move to another drive.
    pub fn relative(&self, file: &Path) -> PathBuf {
        let name = file.file_name().unwrap_or_default();
        self.relative.join(name)
    }
}

/// Longest path that `reg.exe import` opens, also with the prefix `\\?\`; the same for `netsh`.
const MAX_TOOL_PATH: usize = 259;

/// Fails if the programs of Windows cannot open `path`.
pub(in crate::apply) fn check_length(path: &Path) -> io::Result<()> {
    if path.as_os_str().to_string_lossy().encode_utf16().count() <= MAX_TOOL_PATH {
        return Ok(());
    }
    let message = "the folder of SaveKeeper has a path that is too long for reg.exe and netsh";
    Err(io::Error::new(io::ErrorKind::InvalidFilename, message))
}

/// Writes a file for `reg.exe` and checks it. Nobody can write, move or delete it until the
/// result is closed. A file that exists is an error.
pub(super) fn write_new(path: &Path, content: &[u8], sync: SyncFile<'_>) -> io::Result<File> {
    check_length(path)?;
    let mut file = File::create_new(to_extended(path))?;
    file.write_all(content)?;
    sync(&file)?;
    drop(file);
    let mut file = hold(path)?;
    match read_all(&mut file)? == content {
        true => Ok(file),
        false => Err(io::Error::other("the file was changed")),
    }
}

pub(super) fn read(path: &Path) -> io::Result<Vec<u8>> {
    read_all(&mut hold(path)?)
}

pub(in crate::apply) fn read_all(file: &mut File) -> io::Result<Vec<u8>> {
    if file.metadata()?.len() > MAX_BYTES {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(in crate::apply) fn hold(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_SHARE_READ: u32 = 0x1;
        options.share_mode(FILE_SHARE_READ);
    }
    options.open(to_extended(path))
}
