//! Reads back a `dir` container.

use std::collections::HashSet;
use std::fs;
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};

use sk_core::path::to_extended;
use sk_core::CancellationToken;

use super::raw_file::{Buffer, RawFile};
use super::{Contents, OpenError, Opener, Unknown, VerifyError};

/// A folder with a saved backup.
pub(super) struct Folder<'a> {
    /// Extended path.
    root: PathBuf,
    /// Hashes of the paths the manifest has: 16 bytes each instead of whole paths.
    known: HashSet<[u8; 16]>,
    /// The same of the folders these are in.
    folders: HashSet<[u8; 16]>,
    opener: Opener<'a>,
    /// The file being read.
    file: Option<RawFile>,
    buffer: Option<Buffer>,
}

impl<'a> Folder<'a> {
    /// `ignored` are files in the folder that are not a part of the backup.
    pub fn new(root: &Path, ignored: &[&str], opener: Opener<'a>) -> Self {
        Self {
            root: to_extended(root),
            known: ignored.iter().map(|path| key(path)).collect(),
            folders: HashSet::new(),
            opener,
            file: None,
            buffer: None,
        }
    }

    /// Notes that `archive_path` and the folders it is in belong to the backup.
    fn expect(&mut self, archive_path: &str) {
        self.known.insert(key(archive_path));
        let mut path = archive_path;
        while let Some((folder, _)) = path.rsplit_once('/') {
            // The folders above it were noted with it.
            if !self.folders.insert(key(folder)) {
                break;
            }
            path = folder;
        }
    }

    fn path(&self, archive_path: &str) -> PathBuf {
        let mut path = self.root.clone();
        path.extend(archive_path.split('/'));
        path
    }
}

fn key(archive_path: &str) -> [u8; 16] {
    let mut key = [0; 16];
    let hash = blake3::hash(archive_path.as_bytes());
    key.copy_from_slice(&hash.as_bytes()[..16]);
    key
}

impl Contents for Folder<'_> {
    fn open(&mut self, archive_path: &str) -> Result<Box<dyn Read + '_>, OpenError> {
        let path = self.path(archive_path);
        self.expect(archive_path);
        let mut buffer = self
            .file
            .take()
            .map(RawFile::into_buffer)
            .or_else(|| self.buffer.take());
        let opened = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => self.opener.open(&path, &mut buffer),
            // A link is not what was written, wherever it leads.
            Ok(_) => Err(OpenError::Damaged),
            Err(e) => Err(OpenError::Os(e)),
        };
        self.buffer = buffer;
        match opened {
            Ok(file) => Ok(Box::new(self.file.insert(file))),
            Err(OpenError::Os(e)) if e.kind() == ErrorKind::NotFound => Err(OpenError::Damaged),
            Err(e) => Err(e),
        }
    }

    fn has_folder(&mut self, archive_path: &str) -> bool {
        self.expect(archive_path);
        fs::symlink_metadata(self.path(archive_path)).is_ok_and(|meta| meta.is_dir())
    }

    fn check_access(&self) -> io::Result<()> {
        fs::read_dir(&self.root).map(drop)
    }

    fn unknown(
        &mut self,
        cancel: &CancellationToken,
        found: &mut dyn FnMut(Unknown, &str),
    ) -> Result<(), VerifyError> {
        // Relative paths of the folders still to be listed.
        let mut folders = vec![String::new()];
        while let Some(folder) = folders.pop() {
            let path = if folder.is_empty() {
                self.root.clone()
            } else {
                self.path(&folder)
            };
            for entry in fs::read_dir(path).map_err(VerifyError::Unreadable)? {
                if cancel.is_cancelled() {
                    return Err(VerifyError::Cancelled);
                }
                let entry = entry.map_err(VerifyError::Unreadable)?;
                let kind = entry.file_type().map_err(VerifyError::Unreadable)?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let path = if folder.is_empty() {
                    name.into_owned()
                } else {
                    format!("{folder}/{name}")
                };
                if kind.is_dir() {
                    folders.push(path);
                } else if self.folders.contains(&key(&path)) {
                    // A link in the place of a folder: the files are somewhere else.
                    found(Unknown::Mismatch, &path);
                } else if !self.known.contains(&key(&path)) {
                    // A link in the place of a file was found when that was opened.
                    found(Unknown::Foreign, &path);
                }
            }
        }
        Ok(())
    }
}
