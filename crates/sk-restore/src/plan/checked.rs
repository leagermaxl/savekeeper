//! Reads a small file of the backup into the memory and checks it (SPEC-13 FR-13-03).

use std::fs;
use std::io::Read;

use sk_core::path::to_extended;

use super::hash::parse;
use super::EntryProblem;
use crate::{OpenedBackup, RestoreError};

/// Why the content of a file cannot be used.
#[derive(Debug)]
pub(crate) struct ContentProblem {
    pub problem: EntryProblem,
    pub message: String,
}

impl ContentProblem {
    pub fn corrupted(message: &str) -> Self {
        Self {
            problem: EntryProblem::Corrupted,
            message: message.to_owned(),
        }
    }
}

/// The content of the file `archive_path` if it has the `size` and `hash` of the manifest and
/// not more than `limit` bytes. The outer error is a backup that is gone.
pub(crate) fn read(
    backup: &OpenedBackup,
    archive_path: &str,
    size: u64,
    hash: Option<&str>,
    limit: u64,
) -> Result<Result<Vec<u8>, ContentProblem>, RestoreError> {
    if size > limit {
        return Ok(Err(ContentProblem::corrupted("the file is too large")));
    }
    let read = |content: &mut dyn Read| {
        let mut bytes = Vec::new();
        let mut content = content.take(size + 1);
        content.read_to_end(&mut bytes).map(|_| bytes)
    };
    let bytes = match backup.read_file(archive_path, read) {
        Ok(Ok(bytes)) => bytes,
        failed => {
            check_backup(backup)?;
            return Ok(Err(match failed {
                Err(RestoreError::MissingInArchive { .. }) => ContentProblem {
                    problem: EntryProblem::MissingInArchive,
                    message: String::new(),
                },
                Err(e) => ContentProblem::corrupted(&e.to_string()),
                Ok(Err(e)) => ContentProblem::corrupted(&e.to_string()),
                Ok(Ok(_)) => ContentProblem::corrupted(""),
            }));
        }
    };
    if bytes.len() as u64 != size || parse(hash) != Some(blake3::hash(&bytes)) {
        return Ok(Err(ContentProblem::corrupted("the file has another hash")));
    }
    Ok(Ok(bytes))
}

/// Without its drive everything in a backup would look damaged.
pub(crate) fn check_backup(backup: &OpenedBackup) -> Result<(), RestoreError> {
    match fs::metadata(to_extended(backup.path())) {
        Ok(_) => Ok(()),
        Err(source) => Err(RestoreError::Io {
            path: backup.path().to_path_buf(),
            source,
        }),
    }
}
