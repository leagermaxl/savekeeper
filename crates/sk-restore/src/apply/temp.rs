//! The temporary file that becomes the restored one (SPEC-13 §4.3).

use std::ffi::OsStr;
use std::fs::{self, File, FileTimes, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use blake3::Hash;
use sk_backup::{FileAttribute, ManifestEntry};
use sk_core::fs::set_attributes;
use sk_core::path::to_extended;
use sk_core::CancellationToken;
use time::OffsetDateTime;

/// Longest file name of Windows, in UTF-16 units.
const MAX_NAME: usize = 255;
/// Names that are tried.
const MAX_NAMES: u32 = 100;
const BUFFER: usize = 1 << 17;

/// A temporary file of this restore. It is removed on drop, unless it was moved away.
pub(super) struct TempFile {
    path: PathBuf,
    /// Its folder without links, when it was created.
    folder: Option<PathBuf>,
    is_moved: bool,
}

impl TempFile {
    /// A free path in the real folder `folder` for the temporary file of `name`; `fallback` is
    /// used if the name is too long. Nothing is created.
    pub fn free_path(folder: &Path, name: &OsStr, fallback: &str) -> io::Result<PathBuf> {
        for number in 1..=MAX_NAMES {
            let suffix = match number {
                1 => ".sk-tmp".to_owned(),
                number => format!(".sk-tmp{number}"),
            };
            let length = name.to_string_lossy().encode_utf16().count() + suffix.len();
            let mut temp = match length <= MAX_NAME {
                true => name.to_owned(),
                false => fallback.into(),
            };
            temp.push(suffix);
            let path = folder.join(temp);
            match fs::symlink_metadata(to_extended(&path)) {
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(path),
                Err(e) => return Err(e),
                // Somebody's file, or one that a crash has left.
                Ok(_) => {}
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    /// Creates the file. An existing one, also a link, is an error.
    pub fn create(path: PathBuf) -> io::Result<(Self, File)> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(to_extended(&path))?;
        let temp = Self {
            folder: real_folder(&path),
            path,
            is_moved: false,
        };
        Ok((temp, file))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file has its final name now: there is nothing to remove.
    pub fn moved(mut self) {
        self.is_moved = true;
    }

    /// Removes the file; `false` if it may still exist.
    pub fn remove(mut self) -> bool {
        self.is_moved = true;
        self.delete()
    }

    fn delete(&self) -> bool {
        // Another folder may be in the place of the former one, with a file of somebody else.
        if self.folder.is_none() || self.folder != real_folder(&self.path) {
            return false;
        }
        // A read-only file cannot be removed everywhere. What stays is in the journal.
        let _ = set_attributes(&self.path, 0);
        let path = to_extended(&self.path);
        let _ = fs::remove_file(&path);
        fs::symlink_metadata(path).is_err()
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.is_moved {
            self.delete();
        }
    }
}

fn real_folder(path: &Path) -> Option<PathBuf> {
    to_extended(path.parent()?).canonicalize().ok()
}

/// Why a content was not copied.
#[derive(Debug)]
pub(super) enum CopyError {
    /// It is not what the manifest says.
    Corrupted,
    /// The backup cannot be read.
    Read(io::Error),
    /// The file cannot be written.
    Write(io::Error),
    Cancelled,
}

/// Gives `content` to `write` and checks that it has exactly `size` bytes with this hash. No
/// more than `size` bytes are written. `progress` gets the number of bytes so far.
pub(super) fn copy(
    content: &mut dyn Read,
    write: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    size: u64,
    expected: Hash,
    cancel: &CancellationToken,
    progress: &mut dyn FnMut(u64),
) -> Result<(), CopyError> {
    let mut buffer = vec![0; BUFFER];
    let mut hasher = blake3::Hasher::new();
    let mut done = 0;
    loop {
        if cancel.is_cancelled() {
            return Err(CopyError::Cancelled);
        }
        let read = match content.read(&mut buffer) {
            Ok(read) => read,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(CopyError::Read(e)),
        };
        if read == 0 {
            break;
        }
        done += read as u64;
        if done > size {
            return Err(CopyError::Corrupted);
        }
        hasher.update(&buffer[..read]);
        write(&buffer[..read]).map_err(CopyError::Write)?;
        progress(done);
    }
    if done == size && hasher.finalize() == expected {
        Ok(())
    } else {
        Err(CopyError::Corrupted)
    }
}

/// Sets the saved times and exactly the saved attributes; [`set_metadata_again`] after the move.
pub(super) fn set_metadata(path: &Path, file: &File, entry: &ManifestEntry) -> io::Result<()> {
    let times = set_times(file, entry);
    set_attributes(path, attributes(&entry.attributes)).and(times)
}

/// Opens a file or folder only to change its times.
pub(super) fn open_for_times(path: &Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(to_extended(path))
    }
    #[cfg(not(windows))]
    {
        File::open(path)
    }
}

/// Sets again what the move to the final name has changed. Windows gives every moved file the
/// attribute `ARCHIVE`, and for 15 s it gives a file the creation time of the one that had its
/// name before ("file system tunneling").
pub(super) fn set_metadata_again(
    path: &Path,
    entry: &ManifestEntry,
    is_replaced: bool,
) -> io::Result<()> {
    if cfg!(not(windows)) {
        return Ok(());
    }
    if is_replaced && entry.ctime.is_some() {
        set_times(&open_for_times(path)?, entry)?;
    }
    if !entry.attributes.contains(&FileAttribute::Archive) {
        set_attributes(path, attributes(&entry.attributes))?;
    }
    Ok(())
}

pub(super) fn set_times(file: &File, entry: &ManifestEntry) -> io::Result<()> {
    file.set_times(times(entry))
}

fn times(entry: &ManifestEntry) -> FileTimes {
    let mut times = FileTimes::new();
    if let Some(mtime) = entry.mtime.and_then(system_time) {
        times = times.set_modified(mtime);
    }
    #[cfg(windows)]
    if let Some(ctime) = entry.ctime.and_then(system_time) {
        use std::os::windows::fs::FileTimesExt;
        times = times.set_created(ctime);
    }
    times
}

/// `None` for a time that Windows files cannot have: a forged manifest may have any.
fn system_time(time: OffsetDateTime) -> Option<SystemTime> {
    /// 1601-01-02 and 9999-01-01.
    const RANGE: std::ops::Range<i64> = -11_644_387_200..253_370_764_800;
    let seconds = time.unix_timestamp();
    if !RANGE.contains(&seconds) {
        return None;
    }
    let nanos = Duration::from_nanos(time.nanosecond().into());
    let distance = Duration::from_secs(seconds.unsigned_abs());
    let whole = if seconds < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(distance)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(distance)
    };
    whole?.checked_add(nanos)
}

/// `FILE_ATTRIBUTE_*` flags of the saved attributes.
pub(super) fn attributes(attributes: &[FileAttribute]) -> u32 {
    let flag = |attribute: &FileAttribute| match attribute {
        FileAttribute::Readonly => 0x1,
        FileAttribute::Hidden => 0x2,
        FileAttribute::System => 0x4,
        FileAttribute::Archive => 0x20,
    };
    attributes.iter().map(flag).fold(0, |all, flag| all | flag)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::io::Write;

    use super::*;

    /// Endless content that is cancelled in the middle.
    struct Endless<'a> {
        cancel: &'a CancellationToken,
        reads: u32,
    }

    impl Read for Endless<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            if self.reads == 3 {
                self.cancel.cancel();
            }
            Ok(buffer.len())
        }
    }

    fn copy_endless(size: u64) -> (CopyError, u64) {
        let dir = crate::tests::temp();
        let path = dir.path().join("a.sk-tmp");
        let (temp, mut file) = TempFile::create(path.clone()).unwrap();
        let cancel = CancellationToken::new();
        let content = &mut Endless {
            cancel: &cancel,
            reads: 0,
        };
        let hash = blake3::hash(b"");
        let write = &mut |bytes: &[u8]| file.write_all(bytes);
        let copied = copy(content, write, size, hash, &cancel, &mut |_| {});
        let written = file.metadata().unwrap().len();
        drop(file);
        assert!(temp.remove());
        assert!(!path.exists());
        (copied.unwrap_err(), written)
    }

    #[test]
    fn a_large_file_can_be_cancelled() {
        let (error, written) = copy_endless(u64::MAX);
        assert!(matches!(error, CopyError::Cancelled));
        assert_eq!(written, 3 * BUFFER as u64);
    }

    /// A small archive may hold a content that would fill the disk.
    #[test]
    fn no_more_than_the_saved_size_is_written() {
        let (error, written) = copy_endless(BUFFER as u64 + 5);
        assert!(matches!(error, CopyError::Corrupted));
        assert_eq!(written, BUFFER as u64);
    }

    #[test]
    fn an_existing_file_is_never_opened() {
        let dir = crate::tests::temp();
        let path = dir.path().join("a.txt.sk-tmp");
        fs::write(&path, "mine").unwrap();
        let error = TempFile::create(path.clone()).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(path).unwrap(), "mine");
    }
}
