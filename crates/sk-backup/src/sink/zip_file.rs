//! The file of a `zip` container: written, and read once more when files are added to the
//! finished archive ([`ArchiveSink::reopen`](super::ArchiveSink::reopen)).

use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};

use super::zip_layout::Tail;
use super::COPY_BUFFER;

/// A buffered file for reading and writing. It stays open between the two, so that nobody
/// can put another file in its place.
pub(crate) struct ZipFile {
    /// `None` only while the mode changes and after that has failed.
    mode: Option<Mode>,
}

enum Mode {
    Write(BufWriter<File>),
    Read(BufReader<File>),
}

impl ZipFile {
    /// `file` must be at its start.
    pub fn new(file: File) -> Self {
        Self {
            mode: Some(Mode::write(file)),
        }
    }

    fn writer(&mut self) -> io::Result<&mut BufWriter<File>> {
        self.mode = match self.mode.take() {
            Some(Mode::Read(mut reader)) => {
                // What is read ahead does not count.
                let position = reader.stream_position()?;
                let mut file = reader.into_inner();
                file.seek(SeekFrom::Start(position))?;
                Some(Mode::write(file))
            }
            mode => mode,
        };
        match &mut self.mode {
            Some(Mode::Write(writer)) => Ok(writer),
            _ => Err(lost()),
        }
    }

    fn reader(&mut self) -> io::Result<&mut BufReader<File>> {
        self.mode = match self.mode.take() {
            Some(Mode::Write(writer)) => {
                let file = writer
                    .into_inner()
                    .map_err(io::IntoInnerError::into_error)?;
                Some(Mode::Read(BufReader::with_capacity(1 << 16, file)))
            }
            mode => mode,
        };
        match &mut self.mode {
            Some(Mode::Read(reader)) => Ok(reader),
            _ => Err(lost()),
        }
    }
}

impl Mode {
    fn write(file: File) -> Self {
        Self::Write(BufWriter::with_capacity(COPY_BUFFER, file))
    }
}

fn lost() -> io::Error {
    io::Error::other("the archive is closed after an error")
}

impl Write for ZipFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer()?.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer()?.flush()
    }
}

impl Read for ZipFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.reader()?.read(buf)
    }
}

impl Seek for ZipFile {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        match &mut self.mode {
            Some(Mode::Write(writer)) => writer.seek(to),
            Some(Mode::Read(reader)) => reader.seek(to),
            None => Err(lost()),
        }
    }
}

impl Persist for ZipFile {
    fn persist(&mut self) -> io::Result<()> {
        let writer = self.writer()?;
        writer.flush()?;
        writer.get_ref().sync_all()
    }
}

/// A writer whose data can be forced to the disk while it is still open. Opening the
/// archive again for that could fail: an antivirus may already read it.
pub(crate) trait Persist {
    /// Writes buffered data and waits until everything is on the disk.
    fn persist(&mut self) -> io::Result<()>;
}

#[cfg(test)]
impl Persist for io::Cursor<Vec<u8>> {
    fn persist(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A writer that knows its position without a seek, for [`ArchiveSink::size`].
pub(super) struct Tracked<W> {
    pub inner: W,
    pub position: u64,
    /// Only the directory is written from now on: `tail` learns it.
    pub sealing: AtomicBool,
    /// What was written since the last seek.
    pub tail: Tail,
    /// The next write is in another place, or the first one.
    moved: bool,
}

impl<W> Tracked<W> {
    /// `inner` must be at its start.
    pub fn new(inner: W) -> Self {
        Self {
            inner,
            position: 0,
            sealing: AtomicBool::new(false),
            tail: Tail::default(),
            moved: true,
        }
    }
}

impl<R: Read> Read for Tracked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.moved = true;
        self.position += n as u64;
        Ok(n)
    }
}

impl<W: Write> Write for Tracked<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        if self.sealing.load(Ordering::Relaxed) {
            if mem::take(&mut self.moved) {
                self.tail = Tail::at(self.position);
            }
            self.tail.write(buf.get(..n).unwrap_or(buf));
        }
        self.position += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<W: Seek> Seek for Tracked<W> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        // `zip` seeks before it writes a directory again, perhaps to where it is already.
        // Within a directory it only asks for the position.
        self.moved |= !matches!(to, SeekFrom::Current(0));
        self.position = self.inner.seek(to)?;
        Ok(self.position)
    }
}
