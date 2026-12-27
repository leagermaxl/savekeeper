//! Hashes of files in the backup and on this computer (SPEC-13 FR-13-03, FR-13-06).

use std::collections::HashMap;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use blake3::Hash;
use sk_core::fs::{cloud_state, CloudState};
use sk_core::path::to_extended;
use sk_core::CancellationToken;
use time::OffsetDateTime;

use super::claims::Key;
use crate::RestoreError;

const BUFFER: usize = 1 << 17;

/// Hashes of files on this computer with the size and time they had: the next plan, for
/// another strategy or folder, does not read them again.
#[derive(Debug, Default)]
pub(crate) struct HashCache(Mutex<HashMap<Key, Known>>);

#[derive(Debug, Clone, Copy)]
struct Known {
    size: u64,
    mtime: OffsetDateTime,
    hash: Hash,
}

/// What a comparison with a file on this computer has shown.
pub(crate) struct Compared {
    pub same: bool,
    /// Modification time of the file; the one in a folder listing may be outdated.
    pub mtime: Option<OffsetDateTime>,
}

/// Computes hashes until it is cancelled.
pub(crate) struct Hasher<'a> {
    cancel: &'a CancellationToken,
    buffer: Vec<u8>,
}

impl<'a> Hasher<'a> {
    pub fn new(cancel: &'a CancellationToken) -> Self {
        Self {
            cancel,
            buffer: vec![0; BUFFER],
        }
    }

    /// Fails if the user has stopped the plan.
    pub fn check_cancel(&self) -> Result<(), RestoreError> {
        if self.cancel.is_cancelled() {
            Err(RestoreError::Cancelled)
        } else {
            Ok(())
        }
    }

    /// The hash of `content` if it has exactly `size` bytes; no more than that is read. The
    /// outer error is only the cancellation.
    pub fn hash(
        &mut self,
        content: &mut dyn Read,
        size: u64,
    ) -> Result<io::Result<Option<Hash>>, RestoreError> {
        let mut hasher = blake3::Hasher::new();
        let mut left = size;
        loop {
            self.check_cancel()?;
            let read = match content.read(&mut self.buffer) {
                Ok(read) => read as u64,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Ok(Err(e)),
            };
            if read == 0 {
                return Ok(Ok((left == 0).then(|| hasher.finalize())));
            }
            if read > left {
                return Ok(Ok(None));
            }
            left -= read;
            hasher.update(&self.buffer[..read as usize]);
        }
    }

    /// Whether the file at `path` has this content. One that cannot be read, or is only in
    /// the cloud and would have to be downloaded, does not count as the same.
    pub fn compare(
        &mut self,
        cache: &HashCache,
        path: &Path,
        key: Key,
        size: u64,
        expected: Option<Hash>,
    ) -> Result<Option<Compared>, RestoreError> {
        if !matches!(cloud_state(path), Ok(CloudState::Local)) {
            return Ok(None);
        }
        let opened = open(path).and_then(|file| Ok((file.metadata()?, file)));
        let Ok((meta, mut file)) = opened else {
            return Ok(None);
        };
        let mtime = modified(&meta);
        let (Some(expected), true) = (expected, meta.is_file() && meta.len() == size) else {
            return Ok(Some(Compared { same: false, mtime }));
        };
        let known = mtime.and_then(|mtime| cache.get(key, size, mtime));
        let hash = match known {
            Some(hash) => Some(hash),
            None => self.hash(&mut file, size)?.unwrap_or(None),
        };
        if let (Some(hash), Some(mtime)) = (hash, mtime) {
            cache.insert(key, Known { size, mtime, hash });
        }
        let same = hash == Some(expected);
        Ok(Some(Compared { same, mtime }))
    }
}

impl HashCache {
    /// The known hash of the file that has this place, size and time.
    pub fn get(&self, key: Key, size: u64, mtime: OffsetDateTime) -> Option<Hash> {
        let known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = known.get(&key)?;
        (known.size == size && known.mtime == mtime).then_some(known.hash)
    }

    fn insert(&self, key: Key, known: Known) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.insert(key, known);
    }
}

/// The hash in a manifest; `None` if it is missing or is no hash.
pub(crate) fn parse(hash: Option<&str>) -> Option<Hash> {
    Hash::from_hex(hash?).ok()
}

/// Time of the last change. The conversion of `time` panics for years after 9999, which
/// NTFS can have.
pub(crate) fn modified(meta: &Metadata) -> Option<OffsetDateTime> {
    let epoch = OffsetDateTime::UNIX_EPOCH;
    match meta.modified().ok()?.duration_since(UNIX_EPOCH) {
        Ok(after) => epoch.checked_add(after.try_into().ok()?),
        Err(before) => epoch.checked_sub(before.duration().try_into().ok()?),
    }
}

/// Opens a file of the user as the backup does (SPEC-10 §4.3): other programs are not
/// disturbed, nothing is downloaded and a link is not followed.
#[cfg(windows)]
fn open(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
    OpenOptions::new()
        .access_mode(GENERIC_READ)
        .share_mode(FILE_SHARE_ALL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
        .open(to_extended(path))
}

#[cfg(not(windows))]
fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).open(to_extended(path))
}
