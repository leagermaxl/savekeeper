//! `restores/<restore_id>.rollback.jsonl`: which records of the journal are undone.
//!
//! The disk decides what is to be done, not this file. It keeps a second rollback from
//! deleting what a later restore has written to the same places. So a mark that cannot be
//! written stops nothing: a full disk may be the reason why the user undoes the restore.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sk_core::path::to_extended;

use super::super::journal::Lines;

/// What became of one record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(in crate::apply) enum Mark {
    /// The restored file is about to go and the old one to return. If the old one is not in
    /// its folder any more, it has returned.
    Returning,
    /// The old file is back.
    Restored,
    /// The new file or folder is deleted.
    Deleted,
    /// There was nothing to undo.
    Nothing,
    /// The file was changed and stays. A repeated rollback looks at it again.
    Kept,
}

impl Mark {
    /// Whether the record is not looked at any more.
    pub fn is_final(self) -> bool {
        matches!(self, Self::Restored | Self::Deleted | Self::Nothing)
    }
}

#[derive(Serialize, Deserialize)]
struct Line {
    /// Index of the record.
    n: usize,
    mark: Mark,
}

/// Opens the file to add lines, and creates it if there is none.
pub(in crate::apply) type OpenLines<'a> = &'a dyn Fn(&Path) -> io::Result<Box<dyn Lines>>;

pub(in crate::apply) fn open_file(path: &Path) -> io::Result<Box<dyn Lines>> {
    let mut options = OpenOptions::new();
    let options = options.append(true).create(true);
    Ok(Box::new(options.open(to_extended(path))?))
}

/// The marks of a restore.
pub(in crate::apply) struct Marks<'a> {
    path: PathBuf,
    open: OpenLines<'a>,
    lines: Option<Box<dyn Lines>>,
    /// The last line may be without its end.
    is_torn: bool,
    known: HashMap<usize, Mark>,
}

impl<'a> Marks<'a> {
    /// Reads the marks of earlier rollbacks. A damaged line is as good as none.
    pub fn read(path: PathBuf, open: OpenLines<'a>) -> io::Result<Self> {
        let bytes = match fs::read(to_extended(&path)) {
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            result => result?,
        };
        let lines = bytes.split(|byte| *byte == b'\n');
        let lines = lines.filter_map(|line| serde_json::from_slice::<Line>(line).ok());
        Ok(Self {
            path,
            open,
            lines: None,
            is_torn: bytes.last().is_some_and(|byte| *byte != b'\n'),
            known: lines.map(|line| (line.n, line.mark)).collect(),
        })
    }

    pub fn get(&self, n: usize) -> Option<Mark> {
        self.known.get(&n).copied()
    }

    pub fn add(&mut self, n: usize, mark: Mark) {
        if self.get(n) == Some(mark) {
            return;
        }
        self.known.insert(n, mark);
        if self.write(&Line { n, mark }).is_err() {
            self.is_torn = true;
        }
    }

    fn write(&mut self, line: &Line) -> io::Result<()> {
        let mut bytes = Vec::new();
        if self.is_torn {
            bytes.push(b'\n');
        }
        serde_json::to_writer(&mut bytes, line)?;
        bytes.push(b'\n');
        let lines = match &mut self.lines {
            Some(lines) => lines,
            None => self.lines.insert((self.open)(&self.path)?),
        };
        lines.write(&bytes)?;
        self.is_torn = false;
        Ok(())
    }
}
