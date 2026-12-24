//! `entries.jsonl`: manifest entries on disk instead of in memory (SPEC-10
//! §4.4, NFR-10-02), one JSON object per line in write order.
//!
//! In a `dir` backup it lies in the `.partial` folder, for `zip` next to the
//! `.partial` file: `<name>.zip.partial.entries.jsonl` (§4.3).

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use sk_core::path::to_extended;

use crate::ManifestEntry;

/// Writer of `entries.jsonl`.
#[derive(Debug)]
pub(crate) struct EntryLog {
    out: BufWriter<File>,
}

impl EntryLog {
    /// Creates the new file `path`; an existing one is never overwritten.
    pub fn create(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(to_extended(path))?;
        Ok(Self {
            out: BufWriter::new(file),
        })
    }

    /// Appends an entry.
    pub fn append(&mut self, entry: &ManifestEntry) -> io::Result<()> {
        serde_json::to_writer(&mut self.out, entry)?;
        self.out.write_all(b"\n")
    }

    /// Writes buffered entries to the file.
    pub fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}
