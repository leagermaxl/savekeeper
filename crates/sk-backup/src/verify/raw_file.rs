//! Reads a file from the disk, not from the memory of the OS (SPEC-10 §4.3, T-10-11): what
//! was just written is still in the page cache, and a bad USB stick would go unnoticed.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use sk_core::path::to_extended;

/// Bytes read at once.
const CHUNK: usize = 1 << 20;
/// Places, sizes and addresses of uncached reads must be multiples of the sector size.
/// It is 512 or 4096 bytes; this is more than any.
const ALIGN: usize = 1 << 16;

/// A buffered file; on Windows it is read past the page cache where the drive allows it.
/// Elsewhere there is no way without new FFI. The cache of the drive itself stays.
pub(super) struct RawFile {
    file: File,
    length: u64,
    position: u64,
    buffer: Buffer,
}

/// The part of the file from `start`, reused between files.
pub(super) struct Buffer {
    memory: Vec<u8>,
    /// Where the aligned part of `memory` begins.
    aligned: usize,
    start: u64,
    filled: usize,
}

impl Buffer {
    pub fn new() -> Self {
        let memory = vec![0; CHUNK + ALIGN];
        // Without alignment the uncached read fails and the usual one is taken.
        let aligned = memory.as_ptr().align_offset(ALIGN).min(ALIGN);
        Self {
            memory,
            aligned,
            start: 0,
            filled: 0,
        }
    }
}

impl RawFile {
    /// Opens `path`; others may read, write and delete it.
    pub fn open(path: &Path, buffer: Buffer) -> Result<Self, (io::Error, Buffer)> {
        let path = to_extended(path);
        let buffer = match uncached(&path) {
            // Whether the drive takes it shows only the first read.
            Ok(file) => match Self::start(file, buffer) {
                Err((e, buffer)) if is_unsupported(&e) => buffer,
                started => return started,
            },
            Err(e) if is_unsupported(&e) => buffer,
            Err(e) => return Err((e, buffer)),
        };
        match File::open(&path) {
            Ok(file) => Self::start(file, buffer),
            Err(e) => Err((e, buffer)),
        }
    }

    fn start(file: File, buffer: Buffer) -> Result<Self, (io::Error, Buffer)> {
        let length = match file.metadata() {
            Ok(meta) => meta.len(),
            Err(e) => return Err((e, buffer)),
        };
        let mut raw = Self {
            file,
            length,
            position: 0,
            buffer,
        };
        match raw.fill() {
            #[cfg(test)]
            Ok(()) if tests::FAIL_FIRST_READ.get().is_some() => {
                let code = tests::FAIL_FIRST_READ.take().unwrap_or_default();
                Err((io::Error::from_raw_os_error(code), raw.buffer))
            }
            Ok(()) => Ok(raw),
            Err(e) => Err((e, raw.buffer)),
        }
    }

    /// Closes the file.
    pub fn into_buffer(self) -> Buffer {
        self.buffer
    }

    /// Reads the part of the file with the current position.
    fn fill(&mut self) -> io::Result<()> {
        let buffer = &mut self.buffer;
        buffer.filled = 0;
        buffer.start = self.position - self.position % ALIGN as u64;
        let memory = &mut buffer.memory[buffer.aligned..buffer.aligned + CHUNK];
        buffer.filled = read_at(&self.file, memory, buffer.start)?;
        Ok(())
    }

    /// The bytes in the buffer from the current position on.
    fn rest(&self) -> &[u8] {
        let buffer = &self.buffer;
        let filled = &buffer.memory[buffer.aligned..buffer.aligned + buffer.filled];
        self.position
            .checked_sub(buffer.start)
            .and_then(|skip| usize::try_from(skip).ok())
            .and_then(|skip| filled.get(skip..))
            .unwrap_or_default()
    }
}

impl Read for RawFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.rest().is_empty() && self.position < self.length {
            self.fill()?;
        }
        let rest = self.rest();
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        self.position += n as u64;
        Ok(n)
    }
}

impl Seek for RawFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.length.checked_add_signed(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
        };
        self.position = position.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

/// Opens an existing file for reads past the page cache.
fn uncached(path: &Path) -> io::Result<File> {
    #[cfg(test)]
    if let Some(code) = tests::FAIL_UNCACHED.take() {
        return Err(io::Error::from_raw_os_error(code));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING)
            .open(path)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Whether the drive has no uncached reads. After any other error a usual read could give
/// good bytes from the cache while those on the disk are bad.
fn is_unsupported(e: &io::Error) -> bool {
    const ERROR_INVALID_FUNCTION: i32 = 1;
    const ERROR_NOT_SUPPORTED: i32 = 50;
    const ERROR_INVALID_PARAMETER: i32 = 87;
    if cfg!(windows) {
        matches!(
            e.raw_os_error(),
            Some(ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED | ERROR_INVALID_PARAMETER)
        )
    } else {
        e.kind() == io::ErrorKind::Unsupported
    }
}

fn read_at(file: &File, buf: &mut [u8], position: u64) -> io::Result<usize> {
    loop {
        #[cfg(windows)]
        let read = std::os::windows::fs::FileExt::seek_read(file, buf, position);
        #[cfg(not(windows))]
        let read = std::os::unix::fs::FileExt::read_at(file, buf, position);
        match read {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            read => return read,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]

    use std::cell::Cell;
    use std::path::PathBuf;

    use super::*;

    thread_local! {
        /// Error of the next uncached open of this thread ...
        pub(crate) static FAIL_UNCACHED: Cell<Option<i32>> = const { Cell::new(None) };
        /// ... and of the next first read, which is an uncached one if the open works.
        pub(crate) static FAIL_FIRST_READ: Cell<Option<i32>> = const { Cell::new(None) };
    }

    #[test]
    fn reads_like_any_other_file() {
        let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&target).unwrap();
        let dir = tempfile::tempdir_in(target).unwrap();
        let path = dir.path().join("file");
        let mut buffer = Buffer::new();
        for size in [0, 1, ALIGN, CHUNK - 1, CHUNK, 2 * CHUNK + 4097] {
            let content: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            std::fs::write(&path, &content).unwrap();
            let mut raw = RawFile::open(&path, buffer).map_err(|(e, _)| e).unwrap();
            let mut read = Vec::new();
            raw.read_to_end(&mut read).unwrap();
            assert!(read == content, "{size}");
            for at in [0, size / 2, size.saturating_sub(5), size, size + 10] {
                raw.seek(SeekFrom::Start(at as u64)).unwrap();
                read.clear();
                raw.read_to_end(&mut read).unwrap();
                assert!(read == content[at.min(size)..], "{size} from {at}");
            }
            assert_eq!(raw.seek(SeekFrom::End(0)).unwrap(), size as u64);
            assert!(raw.seek(SeekFrom::Current(-1 - size as i64)).is_err());
            buffer = raw.into_buffer();
        }
        let missing = RawFile::open(&dir.path().join("missing"), buffer);
        assert_eq!(missing.err().unwrap().0.kind(), io::ErrorKind::NotFound);
        #[cfg(windows)]
        assert!(uncached(&path).is_ok());
    }
}
