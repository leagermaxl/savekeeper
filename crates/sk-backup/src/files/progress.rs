//! `Event::BackupPhaseStarted` and `Event::BackupProgress` (FR-10-13, SPEC-10 §4.3). Events
//! are not throttled here.

use std::io::{self, Read};

use sk_core::events::{BackupPhase, Event, EventSink};

/// Bytes of one file between two progress events.
const STEP_BYTES: u64 = 8 << 20;

/// Counters of the whole backup, shared by its phases.
#[derive(Debug)]
pub(crate) struct Progress {
    events: EventSink,
    bytes_done: u64,
    bytes_total: u64,
    files_done: u64,
    files_total: u64,
}

impl Progress {
    /// Progress towards the totals of the estimate.
    pub fn new(events: EventSink, bytes_total: u64, files_total: u64) -> Self {
        Self {
            events,
            bytes_done: 0,
            bytes_total,
            files_done: 0,
            files_total,
        }
    }

    /// Reports that `phase` starts now. A phase with nothing to do, or cancelled before it
    /// began, is not reported.
    pub fn phase(&self, phase: BackupPhase) {
        // Nobody listening is not an error.
        let _ = self.events.send(Event::BackupPhaseStarted { phase });
    }

    /// A second pass over the files, counted from the start.
    pub fn again(&self, bytes_total: u64, files_total: u64) -> Self {
        Self::new(self.events.clone(), bytes_total, files_total)
    }

    /// Counts a written file and reports it.
    pub fn file_done(&mut self, bytes: u64, current: &str) {
        self.bytes_done = self.bytes_done.saturating_add(bytes);
        self.files_done += 1;
        self.send(0, current);
    }

    /// Counts the bytes of a part of the current "file" and reports them: a system
    /// export is one file (FR-10-13), whatever it consists of.
    pub fn part_done(&mut self, bytes: u64, current: &str) {
        self.bytes_done = self.bytes_done.saturating_add(bytes);
        self.send(0, current);
    }

    /// Wraps the content of a file, so that a large one is reported while it
    /// is read. Its bytes are counted only by [`file_done`](Self::file_done):
    /// a failed attempt leaves no trace.
    pub fn reader<'a, R: Read>(&'a self, inner: R, current: &'a str) -> ProgressReader<'a, R> {
        ProgressReader {
            progress: self,
            inner,
            current,
            read: 0,
            reported: 0,
        }
    }

    /// Sends the counters plus `in_file` bytes of the file being read. Files
    /// may have grown since the scan: done never exceeds the total.
    fn send(&self, in_file: u64, current: &str) {
        let bytes_done = self.bytes_done.saturating_add(in_file);
        // Nobody listening is not an error.
        let _ = self.events.send(Event::BackupProgress {
            bytes_done,
            bytes_total: self.bytes_total.max(bytes_done),
            files_done: self.files_done,
            files_total: self.files_total.max(self.files_done),
            current: Some(current.to_owned()),
        });
    }
}

/// See [`Progress::reader`].
#[derive(Debug)]
pub(crate) struct ProgressReader<'a, R> {
    progress: &'a Progress,
    inner: R,
    current: &'a str,
    read: u64,
    reported: u64,
}

impl<R: Read> Read for ProgressReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        if self.read - self.reported >= STEP_BYTES {
            self.reported = self.read;
            self.progress.send(self.read, self.current);
        }
        Ok(n)
    }
}
