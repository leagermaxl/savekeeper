//! Lets a search see that a drive answers, and stop reading it.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

/// Shared by a search and its thread for one drive.
#[derive(Debug, Default)]
pub(super) struct Watch {
    /// Number of requests that the drive has answered.
    pub answers: AtomicU64,
    /// Nobody waits for the drive any more.
    pub stopped: AtomicBool,
}

impl Watch {
    /// To call after every request to the drive. Fails if nobody waits for the rest.
    pub fn answered(&self) -> io::Result<()> {
        self.answers.fetch_add(1, Ordering::Relaxed);
        if self.stopped.load(Ordering::Relaxed) {
            // Not `Interrupted`: that one makes std try again.
            return Err(io::Error::other("the search has ended"));
        }
        Ok(())
    }
}

/// A reader of an untrusted file: it reports to a [`Watch`] and gives no more than a number
/// of bytes, because what is read may stay in memory.
pub(super) struct Watched<R> {
    inner: R,
    watch: Arc<Watch>,
    left: u64,
}

impl<R> Watched<R> {
    pub fn new(inner: R, watch: &Arc<Watch>, max_bytes: u64) -> Self {
        Self {
            inner,
            watch: Arc::clone(watch),
            left: max_bytes,
        }
    }
}

impl<R: Read> Read for Watched<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // One byte more shows whether there is more.
        let most = usize::try_from(self.left.saturating_add(1)).unwrap_or(usize::MAX);
        let length = buf.len().min(most);
        let read = self.inner.read(&mut buf[..length])?;
        self.watch.answered()?;
        let left = self.left.checked_sub(read as u64);
        // Nothing more if it is tried again.
        self.left = left.unwrap_or(0);
        left.map(|_| read)
            .ok_or_else(|| io::Error::other("too much to read"))
    }
}

impl<R: Seek> Seek for Watched<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to)
    }
}
