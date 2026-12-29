//! What the registry step does with the registry of this computer; tests have their own.

use std::io::{self, ErrorKind};
use std::path::Path;

use sk_core::CancellationToken;
use sk_system::{block_on, import_registry, ExportError};

use super::super::report::RestoreErrorCode;
use crate::reg_file::RegFile;

/// `HKEY_CURRENT_USER`.
pub(in crate::apply) trait RegAccess: Sync {
    /// The keys and values of `like` as they are now; what does not exist is left out. Anything
    /// that cannot be read is an error.
    fn read(&self, like: &RegFile) -> io::Result<RegFile>;
    /// Sets the values of `file`, which was made by [`RegFile::to_bytes`].
    fn import(&self, file: &Path, cancel: &CancellationToken) -> Result<(), ExportError>;
}

/// The registry of this computer: read directly, written by `reg.exe`.
pub(in crate::apply) struct RegExe;

impl RegAccess for RegExe {
    fn read(&self, like: &RegFile) -> io::Result<RegFile> {
        like.read_now()
    }

    fn import(&self, file: &Path, cancel: &CancellationToken) -> Result<(), ExportError> {
        // Its length is checked, and a prefix would only make it longer.
        block_on(import_registry(file, cancel))
    }
}

/// Whether the values of `file` are really there after its import.
pub(super) fn is_set(access: &dyn RegAccess, file: &RegFile) -> bool {
    access.read(file).is_ok_and(|now| now.contains(file))
}

/// The code of a failed import, and whether it has surely changed nothing.
pub(super) fn import_code(e: &ExportError) -> (RestoreErrorCode, bool) {
    match e {
        ExportError::NotAvailable => (RestoreErrorCode::RegistryDisabled, true),
        // There is no such program. Any other error may come after its start, such as one of
        // its pipes.
        ExportError::Io(e) if e.kind() == ErrorKind::NotFound => {
            (RestoreErrorCode::RegistryToolMissing, true)
        }
        ExportError::Timeout => (RestoreErrorCode::RegistryTimeout, false),
        ExportError::Cancelled => (RestoreErrorCode::Cancelled, false),
        ExportError::Io(_) | ExportError::ProcessFailed { .. } | ExportError::NeedsElevation => {
            (RestoreErrorCode::RegistryImportFailed, false)
        }
    }
}
