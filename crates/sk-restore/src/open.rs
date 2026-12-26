//! Opens a backup (SPEC-13 §4.1, T-13-01).

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use secrecy::SecretString;
use sk_backup::BackupManifest;
use sk_core::path::to_extended;

use crate::container::{Container, OpenError, ReadError};
use crate::manifest::{self, ManifestError};
use crate::plan::HashCache;
use crate::{paths, RestoreError};

/// A backup to open.
#[derive(Debug, Clone)]
pub struct BackupSource {
    /// `<name>.zip`, `<name>.zip.age` or the folder of a `dir` backup. The kind is
    /// recognized by the content, not by the name.
    pub path: PathBuf,
    /// Passphrase of an encrypted backup; not used for others.
    pub passphrase: Option<SecretString>,
}

/// An open backup whose paths are all safe. It is only read, never changed.
pub struct OpenedBackup {
    /// The manifest, `format` and `schema_version` checked. Its `status` may be any
    /// (FR-13-02).
    ///
    /// Before a part of `original_name` gets into a target path: if it has only dots and
    /// spaces (`...`, `.. `), use the escaped one from `archive_path` instead, because
    /// Windows may shorten it to `..` (§4.1).
    pub manifest: BackupManifest,
    path: PathBuf,
    container: Container,
    /// Hashes of the files that are already on this computer, for the next plan.
    pub(crate) hashes: HashCache,
}

impl fmt::Debug for OpenedBackup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenedBackup")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// Opens a backup and checks `format`, `schema_version` and all paths in it: with an unsafe
/// one the whole backup is refused ([`RestoreError::Untrusted`]).
///
/// The contents of the files are not checked here (FR-13-03). An encrypted backup takes
/// about a second: the key derivation is slow on purpose.
pub fn open(src: BackupSource) -> Result<OpenedBackup, RestoreError> {
    let path = std::path::absolute(&src.path).unwrap_or(src.path);
    let container = match Container::open(&to_extended(&path), src.passphrase) {
        Ok(container) => container,
        Err(OpenError::Foreign) => return Err(RestoreError::NotABackup { path }),
        Err(OpenError::PassphraseRequired) => return Err(RestoreError::PassphraseRequired),
        Err(OpenError::BadPassphrase) => return Err(RestoreError::BadPassphrase),
        Err(OpenError::Read(e)) => return Err(read_error(&path, "", e)),
    };
    let manifest = match manifest::read(&container) {
        Ok(manifest) => manifest,
        Err(ManifestError::Foreign) => return Err(RestoreError::NotABackup { path }),
        Err(ManifestError::Newer(found)) => {
            return Err(RestoreError::NewerSchema {
                found,
                supported: BackupManifest::SCHEMA_VERSION,
            })
        }
        Err(ManifestError::Read(e)) => return Err(read_error(&path, "", e)),
    };
    paths::check_manifest(&manifest)?;
    container.check_names()?;
    Ok(OpenedBackup {
        manifest,
        path,
        container,
        hashes: HashCache::default(),
    })
}

impl OpenedBackup {
    /// Absolute path of the backup.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Gives the content of the file at `archive_path` to `read` as a stream and returns
    /// its result. The content is what the backup has: compare size and hash with the
    /// manifest, and do not read more than its size.
    ///
    /// Only one file of an archive is read at a time, so `read` must not read another one
    /// of the same backup.
    pub fn read_file<T>(
        &self,
        archive_path: &str,
        read: impl FnOnce(&mut dyn Read) -> T,
    ) -> Result<T, RestoreError> {
        paths::check_archive_path(archive_path)?;
        self.container
            .read(archive_path, read)
            .map_err(|e| read_error(&self.path, archive_path, e))
    }
}

fn read_error(path: &Path, archive_path: &str, e: ReadError) -> RestoreError {
    let path = path.to_path_buf();
    match e {
        ReadError::Missing => RestoreError::MissingInArchive {
            archive_path: archive_path.to_owned(),
        },
        ReadError::Damaged(reason) => RestoreError::Damaged { path, reason },
        ReadError::Os(source) => RestoreError::Io { path, source },
    }
}
