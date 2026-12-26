//! Reads the files of a backup: a `zip`, an encrypted one, or a folder (SPEC-10 §4.2).

use std::fs::{self, File};
use std::io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom};
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use age::{DecryptError, Decryptor};
use secrecy::SecretString;
use sk_backup::MAX_WORK_FACTOR;
use zip::read::{ArchiveOffset, Config};
use zip::result::ZipError;
use zip::ZipArchive;

use crate::paths::check_zip_name;
use crate::zip_end::{self, Limits};
use crate::RestoreError;

/// Start of every age file, whatever its version.
pub(crate) const AGE_MAGIC: &[u8] = b"age-encryption.org/";
/// Start of a `zip` with at least one file.
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
/// Backups start at the start of the file, nothing is guessed.
const ZIP_CONFIG: Config = Config {
    archive_offset: ArchiveOffset::Known(0),
};

/// The largest archive that is opened: its list of files stays in memory.
const LIMITS: Limits = Limits {
    files: 5_000_000,
    bytes: 2 << 30,
};

/// Where the files of a backup are.
pub(crate) enum Container {
    /// Used by one reader at a time.
    Zip(Mutex<ZipArchive<Box<dyn Source>>>),
    /// Extended path of the folder.
    Dir(PathBuf),
}

/// The bytes of a `zip`, decrypted if necessary.
pub(crate) trait Source: Read + Seek + Send {}

impl<T: Read + Seek + Send> Source for T {}

/// Why a container cannot be opened.
#[derive(Debug)]
pub(crate) enum OpenError {
    /// It is neither a folder nor a (passphrase-encrypted) `zip`.
    Foreign,
    PassphraseRequired,
    BadPassphrase,
    Read(ReadError),
}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        Self::Read(e.into())
    }
}

/// Why a file of the container cannot be read.
#[derive(Debug)]
pub(crate) enum ReadError {
    /// It is not there.
    Missing,
    /// The container is damaged.
    Damaged(String),
    /// The OS failed.
    Os(io::Error),
}

impl From<io::Error> for ReadError {
    fn from(e: io::Error) -> Self {
        // The libraries report damage as I/O errors too, but not with a code of the OS.
        match e.raw_os_error() {
            Some(_) => Self::Os(e),
            None => Self::Damaged(e.to_string()),
        }
    }
}

impl From<ZipError> for ReadError {
    fn from(e: ZipError) -> Self {
        match e {
            ZipError::Io(e) => e.into(),
            ZipError::FileNotFound => Self::Missing,
            e => Self::Damaged(e.to_string()),
        }
    }
}

impl Container {
    /// Opens the folder or file at the extended path `path`, read-only. What it is shows
    /// its content, not its name.
    pub fn open(path: &Path, passphrase: Option<SecretString>) -> Result<Self, OpenError> {
        if fs::metadata(path)?.is_dir() {
            return Ok(Self::Dir(path.to_path_buf()));
        }
        let mut file = File::open(path)?;
        let source: Box<dyn Source> = if starts_with(&mut file, AGE_MAGIC)? {
            let passphrase = passphrase.ok_or(OpenError::PassphraseRequired)?;
            Box::new(decrypt(file, passphrase)?)
        } else {
            Box::new(BufReader::new(file))
        };
        Self::open_zip(source, LIMITS)
    }

    /// Opens a decrypted archive, at its start. One with a larger list of files than `limits`
    /// counts as damaged.
    pub fn open_zip(mut source: Box<dyn Source>, limits: Limits) -> Result<Self, OpenError> {
        let looks_like_zip = starts_with(&mut source, ZIP_MAGIC)?;
        let zip = zip_end::check(&mut source, limits)
            .and_then(|()| Ok(ZipArchive::with_config(ZIP_CONFIG, source)?));
        match zip {
            Ok(zip) => Ok(Self::Zip(Mutex::new(zip))),
            Err(ReadError::Damaged(_)) if !looks_like_zip => Err(OpenError::Foreign),
            Err(e) => Err(OpenError::Read(e)),
        }
    }

    /// Refuses an archive that has a file with an unsafe name. A folder cannot have one.
    pub fn check_names(&self) -> Result<(), RestoreError> {
        match self {
            Self::Zip(zip) => lock(zip).file_names_raw().try_for_each(check_zip_name),
            Self::Dir(_) => Ok(()),
        }
    }

    /// Gives the content of the file at `archive_path`, which must be a checked path, to
    /// `read`.
    pub fn read<T>(
        &self,
        archive_path: &str,
        read: impl FnOnce(&mut dyn Read) -> T,
    ) -> Result<T, ReadError> {
        match self {
            Self::Zip(zip) => {
                let mut zip = lock(zip);
                let mut file = zip.by_name(archive_path)?;
                Ok(read(&mut file))
            }
            Self::Dir(root) => Ok(read(&mut open_in(root, archive_path)?)),
        }
    }
}

/// Every read of an archive begins with a seek, so a panic in another one does no harm.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Opens a file in the folder `root`. Links are not followed: the backup has none, and
/// they lead out of it.
fn open_in(root: &Path, archive_path: &str) -> Result<File, ReadError> {
    let mut path = root.to_path_buf();
    let mut is_file = false;
    for name in archive_path.split('/') {
        path.push(name);
        let kind = match fs::symlink_metadata(&path) {
            Ok(meta) => meta.file_type(),
            // On Linux a file in the place of a folder is another error than on Windows.
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
                return Err(ReadError::Missing)
            }
            Err(e) => return Err(ReadError::Os(e)),
        };
        if kind.is_symlink() {
            return Err(ReadError::Damaged(format!("{archive_path} is a link")));
        }
        is_file = kind.is_file();
    }
    if !is_file {
        return Err(ReadError::Missing);
    }
    File::open(path).map_err(ReadError::Os)
}

/// Whether `source`, which is at its start and stays there, starts with `magic`.
pub(crate) fn starts_with(source: &mut (impl Read + Seek), magic: &[u8]) -> io::Result<bool> {
    let mut head = Vec::with_capacity(magic.len());
    let mut start = source.by_ref().take(magic.len() as u64);
    start.read_to_end(&mut head)?;
    source.seek(SeekFrom::Start(0))?;
    Ok(head == magic)
}

/// Decrypts `file` while it is read. The format allows to read it from any place, so no
/// decrypted copy gets on a disk.
fn decrypt(file: File, passphrase: SecretString) -> Result<impl Source, OpenError> {
    let mut identity = age::scrypt::Identity::new(passphrase);
    identity.set_max_work_factor(MAX_WORK_FACTOR);
    Decryptor::new_buffered(BufReader::with_capacity(1 << 16, file))
        .and_then(|decryptor| decryptor.decrypt(iter::once(&identity as _)))
        .map_err(|e| match e {
            DecryptError::Io(e) => e.into(),
            DecryptError::DecryptionFailed => OpenError::BadPassphrase,
            // Encrypted for a key, or by a later version of age.
            DecryptError::NoMatchingKeys | DecryptError::UnknownFormat => OpenError::Foreign,
            e => OpenError::Read(ReadError::Damaged(e.to_string())),
        })
}
