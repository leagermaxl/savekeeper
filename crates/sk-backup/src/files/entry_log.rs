//! `entries.jsonl`: manifest entries on disk instead of in memory (SPEC-10
//! §4.4, NFR-10-02), one JSON object per line in write order.
//!
//! In a `dir` backup it lies in the `.partial` folder, for `zip` next to the
//! `.partial` file: `<name>.zip.partial.entries.jsonl` (§4.3).

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use sk_core::path::to_extended;

use crate::sink::not_replaceable;
use crate::ManifestEntry;

/// Number, total length and blake3 of lines.
#[derive(Debug, Clone, Default)]
pub(crate) struct Lines {
    pub count: u64,
    pub bytes: u64,
    hasher: blake3::Hasher,
}

impl Lines {
    /// Adds a line, given with its end.
    pub fn add(&mut self, line: &[u8]) {
        self.count += 1;
        self.bytes += line.len() as u64;
        self.hasher.update(line);
    }

    /// blake3 of everything added.
    pub fn hash(&self) -> blake3::Hash {
        self.hasher.finalize()
    }
}

impl PartialEq for Lines {
    fn eq(&self, other: &Self) -> bool {
        (self.count, self.bytes, self.hash()) == (other.count, other.bytes, other.hash())
    }
}

/// Writer of `entries.jsonl`.
#[derive(Debug)]
pub(crate) struct EntryLog {
    out: BufWriter<File>,
    written: Lines,
}

impl EntryLog {
    /// Creates the new file `path`; an existing one is never overwritten.
    pub fn create(path: &Path) -> io::Result<Self> {
        let file = not_replaceable(OpenOptions::new().read(true).write(true).create_new(true))
            .open(to_extended(path))?;
        Ok(Self {
            out: BufWriter::new(file),
            written: Lines::default(),
        })
    }

    /// Appends an entry.
    pub fn append(&mut self, entry: &ManifestEntry) -> io::Result<()> {
        let mut line = serde_json::to_vec(entry)?;
        line.push(b'\n');
        self.out.write_all(&line)?;
        self.written.add(&line);
        Ok(())
    }

    /// The entries appended so far: what the file must hold.
    pub fn written(&self) -> &Lines {
        &self.written
    }

    /// Writes buffered entries to the file.
    pub fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }

    /// Writes the entries to the file and waits until they are on the disk.
    pub fn persist(&mut self) -> io::Result<()> {
        self.flush()?;
        self.out.get_ref().sync_data()
    }

    /// The file, at its start, to read it back. It is the same open file, so nothing can
    /// come in between; for the same reason nothing may be appended after this.
    pub fn read_back(&mut self) -> io::Result<File> {
        self.flush()?;
        let mut file = self.out.get_ref().try_clone()?;
        file.seek(SeekFrom::Start(0))?;
        Ok(file)
    }
}
