//! Encryption of a finished `zip` with a passphrase (FR-10-10, SPEC-10 §4.7, T-10-12):
//! the age format, so that `age -d` opens it too.
//!
//! The plain archive is removed after this, and the user wipes the system. So the
//! encrypted file is read back from the disk and decrypted before it is trusted
//! ([`check`]).

use std::fs::File;
use std::io::{self, BufReader, BufWriter, ErrorKind, Read, Write};
use std::iter;
use std::path::Path;

use age::{DecryptError, Decryptor, Encryptor};
use secrecy::ExposeSecret;
use sk_core::events::BackupPhase;
use sk_core::CancellationToken;

use crate::files::Progress;
use crate::source::{Hashed, HashingReader};
use crate::verify::{open_raw, VerifyError};
use crate::{Passphrase, RetryPolicy};

/// Shortest passphrase of an encrypted backup, in characters (SPEC-10 §4.7).
pub const MIN_PASSPHRASE_CHARS: usize = 8;
/// Bytes processed between two checks of the cancellation.
const CHUNK: usize = 1 << 20;
/// Bytes written between two flushes to the disk. With one flush at the end a slow drive
/// would take many seconds for it, during which nothing can be cancelled (FR-10-08).
const SYNC_BYTES: usize = 4 << 20;
/// Work factor (log2) of the key derivation, 256 MiB of memory. Not the default of the
/// library: that one grows with the speed of the machine, up to 1 GiB and more, and a slow
/// PC might not open the file.
const WORK_FACTOR: u8 = 18;
/// Largest scrypt work factor (log2) of an encrypted backup that is opened, the same as
/// `age -d` accepts (SPEC-10 §4.7). The limit of the library depends on how busy the machine
/// is at the moment.
pub const MAX_WORK_FACTOR: u8 = 22;

/// Whether the passphrase has [`MIN_PASSPHRASE_CHARS`] characters, however many bytes.
pub(crate) fn is_long_enough(passphrase: &Passphrase) -> bool {
    passphrase.expose_secret().chars().count() >= MIN_PASSPHRASE_CHARS
}

/// Why there is no encrypted file.
#[derive(Debug)]
pub(crate) enum EncryptError {
    /// Cancelled by the user.
    Cancelled,
    /// Reading or writing failed, or the encrypted file is not what was written.
    Failed(io::Error),
}

impl From<io::Error> for EncryptError {
    fn from(e: io::Error) -> Self {
        Self::Failed(e)
    }
}

impl From<VerifyError> for EncryptError {
    fn from(e: VerifyError) -> Self {
        match e {
            VerifyError::Cancelled => Self::Cancelled,
            VerifyError::Unreadable(e) | VerifyError::EntryLog(e) => Self::Failed(e),
        }
    }
}

/// What both passes need.
pub(crate) struct Job<'a> {
    /// Counters of one pass over the archive.
    pub progress: Progress,
    /// Name of the encrypted file in the events.
    pub shown: &'a str,
    /// Retries of a file that another program holds.
    pub retry: &'a RetryPolicy,
    /// Cancellation of the backup.
    pub cancel: &'a CancellationToken,
}

/// Encrypts the file `plain` into the new file `out` and puts it on the disk. Returns the
/// hash of what was encrypted.
///
/// The key derivation ([`WORK_FACTOR`]) cannot be interrupted: usually less than a second,
/// longer on a slow PC.
pub(crate) fn encrypt(
    plain: &Path,
    out: File,
    passphrase: &Passphrase,
    mut job: Job<'_>,
) -> Result<Hashed, EncryptError> {
    job.start(BackupPhase::Encrypt)?;
    let content = open_raw(plain, job.retry, job.cancel)?;
    let encryptor = encryptor(passphrase.clone())?;
    let out = Synced {
        file: out,
        unsynced: 0,
    };
    let mut out = encryptor.wrap_output(BufWriter::with_capacity(CHUNK, out))?;
    let hashed = job.pump(content, &mut |chunk| out.write_all(chunk))?;
    let out = out.finish()?.into_inner();
    let out = out.map_err(io::IntoInnerError::into_error)?;
    out.file.sync_all()?;
    Ok(hashed)
}

/// Reads the closed file `encrypted` back from the disk, decrypts all of it and compares
/// the content with `expected`.
pub(crate) fn check(
    encrypted: &Path,
    expected: &Hashed,
    passphrase: Passphrase,
    mut job: Job<'_>,
) -> Result<(), EncryptError> {
    job.start(BackupPhase::CheckEncrypted)?;
    let file = open_raw(encrypted, job.retry, job.cancel)?;
    let file = BufReader::with_capacity(1 << 16, file);
    let mut identity = age::scrypt::Identity::new(passphrase);
    identity.set_max_work_factor(MAX_WORK_FACTOR);
    let content = Decryptor::new_buffered(file)
        .and_then(|decryptor| decryptor.decrypt(iter::once(&identity as _)))
        .map_err(|e| match e {
            DecryptError::Io(e) => e,
            e => io::Error::new(ErrorKind::InvalidData, e),
        })?;
    let hashed = job.pump(content, &mut |_| Ok(()))?;
    if hashed != *expected {
        return Err(EncryptError::Failed(io::Error::new(
            ErrorKind::InvalidData,
            "the encrypted file has another content than the backup",
        )));
    }
    Ok(())
}

fn encryptor(passphrase: Passphrase) -> io::Result<Encryptor> {
    let work_factor = WORK_FACTOR;
    #[cfg(test)]
    let work_factor = tests::FAST_WORK_FACTOR.get().unwrap_or(work_factor);
    let mut recipient = age::scrypt::Recipient::new(passphrase);
    recipient.set_work_factor(work_factor);
    Encryptor::with_recipients(iter::once(&recipient as _)).map_err(io::Error::other)
}

impl Job<'_> {
    /// Reports the pass before the key derivation, which takes a while.
    fn start(&mut self, phase: BackupPhase) -> Result<(), EncryptError> {
        if self.cancel.is_cancelled() {
            return Err(EncryptError::Cancelled);
        }
        self.progress.phase(phase);
        self.progress.part_done(0, self.shown);
        Ok(())
    }

    /// Passes everything in `content` on to `out`.
    fn pump(
        &mut self,
        content: impl Read,
        out: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<Hashed, EncryptError> {
        let mut content = HashingReader::new(self.progress.reader(content, self.shown));
        let mut chunk = vec![0; CHUNK];
        loop {
            if self.cancel.is_cancelled() {
                return Err(EncryptError::Cancelled);
            }
            match content.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => out(chunk.get(..n).unwrap_or(&chunk))?,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
        let hashed = content.finish();
        self.progress.file_done(hashed.bytes, self.shown);
        Ok(hashed)
    }
}

/// A file that is flushed to the disk every [`SYNC_BYTES`].
struct Synced {
    file: File,
    unsynced: usize,
}

impl Write for Synced {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.file.write(buf)?;
        self.unsynced += n;
        if self.unsynced >= SYNC_BYTES {
            self.file.sync_data()?;
            self.unsynced = 0;
        }
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]

    use std::cell::Cell;

    use super::*;

    thread_local! {
        /// Work factor of this thread; `None` is [`WORK_FACTOR`], as in the program.
        pub(crate) static FAST_WORK_FACTOR: Cell<Option<u8>> = const { Cell::new(Some(2)) };
    }

    fn pump(
        cancel: &CancellationToken,
        content: impl Read,
        out: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<Hashed, EncryptError> {
        let (events, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let mut job = Job {
            progress: Progress::new(events, 0, 1),
            shown: "x",
            retry: &RetryPolicy::default(),
            cancel,
        };
        job.pump(content, out)
    }

    #[test]
    fn length_is_counted_in_characters() {
        for (passphrase, ok) in [
            ("1234567", false),
            ("12345678", true),
            ("пароль1", false),
            ("пароль12", true),
            ("", false),
        ] {
            let passphrase = Passphrase::from(passphrase);
            assert_eq!(is_long_enough(&passphrase), ok);
        }
    }

    #[test]
    fn work_factor_does_not_depend_on_the_machine() {
        FAST_WORK_FACTOR.set(None);
        let encryptor = encryptor(Passphrase::from("correct horse")).unwrap();
        let mut file = Vec::new();
        encryptor.wrap_output(&mut file).unwrap().finish().unwrap();
        let header = String::from_utf8_lossy(&file);
        let stanza = header.lines().nth(1).unwrap();
        let fields: Vec<_> = stanza.split(' ').collect();
        assert!(matches!(fields[..], ["->", "scrypt", _, "18"]), "{stanza}");
    }

    #[test]
    fn cancellation_stops_after_one_chunk() {
        let cancel = CancellationToken::new();
        let mut written = 0;
        let result = pump(&cancel, io::repeat(1), &mut |chunk| {
            written += chunk.len();
            cancel.cancel();
            Ok(())
        });
        assert!(matches!(result, Err(EncryptError::Cancelled)));
        assert_eq!(written, CHUNK);
    }

    #[test]
    fn full_disk_stops_the_pass() {
        let result = pump(&CancellationToken::new(), io::repeat(1), &mut |_| {
            Err(ErrorKind::StorageFull.into())
        });
        assert!(
            matches!(result, Err(EncryptError::Failed(e)) if e.kind() == ErrorKind::StorageFull)
        );
    }
}
