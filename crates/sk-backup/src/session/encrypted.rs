//! The end of an encrypted backup (FR-10-10, SPEC-10 §4.7, T-10-12).
//!
//! 1. `<name>.zip.partial` is complete and closed, and verified if that is wanted.
//! 2. It is encrypted into `<name>.zip.age.partial`, which is flushed and closed.
//! 3. That file is read back from the disk, decrypted and compared.
//! 4. It gets its final name `<name>.zip.age`, never replacing anything.
//! 5. `<name>.README.txt` tells how to decrypt it.
//! 6. The plain `<name>.zip.partial` is removed.
//!
//! So after a crash at any point there is the complete plain archive, the complete
//! encrypted one under its final name, or both. Until step 4 any error leaves the plain
//! archive; after it nothing fails the backup.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::PathBuf;

use sk_core::events::{Event, LogLevel};
use sk_core::path::to_extended;
use sk_core::CancellationToken;

use super::end::with_left;
use super::owned::{Kind, Owned};
use super::BackupSession;
use crate::encrypt::{check, encrypt, EncryptError, Job};
use crate::sink::not_replaceable;
use crate::{BackupContext, BackupError, BackupManifest, BackupResult, Passphrase};

/// `<name>.README.txt`: nothing in it depends on the backup.
const INSTRUCTIONS: &str = include_str!("../../templates/encrypted.README.txt");

/// Steps after which tests stop the encryption.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    /// The empty encrypted file is there.
    Created,
    /// It is written and closed, but not checked.
    Encrypted,
    /// It is checked.
    Checked,
    /// It has its final name.
    Renamed,
    /// The instructions are written.
    Instructed,
}

/// Called after every [`Step`]; its errors count only before the final name is given.
#[cfg(test)]
pub(super) type OnStep = Box<dyn FnMut(Step) -> io::Result<()> + Send>;

impl BackupSession {
    /// Encrypts the complete and closed container and gives the result its final name.
    pub(super) fn finish_encrypted(
        mut self,
        mut manifest: BackupManifest,
        passphrase: Passphrase,
        ctx: &BackupContext,
    ) -> Result<BackupResult, BackupError> {
        // It is closed now, but must not be taken for a leftover (`remove_stale_partial`): until
        // the encrypted file is checked, it is the only good copy.
        self.partial = self.partial.hold();
        let (mut encrypted, out) = match self.create_encrypted(ctx) {
            Ok(created) => created,
            Err(e) => return Err(self.stop_encryption(e.into(), None, manifest)),
        };
        let size = match self.encrypt(&encrypted, out, &manifest, passphrase, &ctx.cancel) {
            Ok(size) => size,
            Err(stop) => return Err(self.stop_encryption(stop, Some(encrypted), manifest)),
        };
        // It is good: from here on it is not removed any more.
        encrypted.keep();
        manifest.totals.archive_bytes = size;
        let (output_path, number) = match self.rename(encrypted.path()) {
            Ok(renamed) => renamed,
            Err(source) => {
                return Err(BackupError::Rename {
                    partial: encrypted.path().to_path_buf(),
                    unencrypted_copy: Some(self.partial.path().to_path_buf()),
                    manifest: Box::new(manifest),
                    source,
                })
            }
        };
        #[cfg(test)]
        let _ = self.step(Step::Renamed);
        self.write_instructions(number, ctx);
        #[cfg(test)]
        let _ = self.step(Step::Instructed);
        let unencrypted_copy = self.partial.remove().err().map(|e| {
            self.partial.report(&e);
            self.partial.path().to_path_buf()
        });
        Ok(BackupResult {
            output_path,
            unencrypted_copy,
            status: manifest.status,
            manifest,
        })
    }

    /// Creates the empty `<name>.zip.age.partial`.
    fn create_encrypted(&self, ctx: &BackupContext) -> io::Result<(Owned, File)> {
        let mut number = self.number;
        loop {
            let path = self.names.encrypted_partial(number);
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            match not_replaceable(&mut options).open(to_extended(&path)) {
                Ok(out) => {
                    return Ok((Owned::new(path, Kind::File, &ctx.env, &ctx.events), out));
                }
                // Somebody else's.
                Err(e) if e.kind() == ErrorKind::AlreadyExists => number += 1,
                Err(e) => return Err(e),
            }
        }
    }

    /// Steps 2 and 3: writes the encrypted file and checks it. Returns its size.
    fn encrypt(
        &mut self,
        encrypted: &Owned,
        out: File,
        manifest: &BackupManifest,
        passphrase: Passphrase,
        cancel: &CancellationToken,
    ) -> Result<u64, EncryptError> {
        #[cfg(test)]
        self.step(Step::Created)?;
        let plain_size = manifest.totals.archive_bytes;
        let shown = self.names.output(self.number);
        let shown = shown.file_name().unwrap_or_default().to_string_lossy();
        let job = self.encrypt_job(plain_size, &shown, cancel);
        let hashed = encrypt(self.partial.path(), out, &passphrase, job)?;
        if hashed.bytes != plain_size {
            return Err(EncryptError::Failed(io::Error::new(
                ErrorKind::InvalidData,
                "the size of the backup has changed since it was written",
            )));
        }
        #[cfg(test)]
        self.step(Step::Encrypted)?;
        let job = self.encrypt_job(plain_size, &shown, cancel);
        check(encrypted.path(), &hashed, passphrase, job)?;
        let size = std::fs::metadata(to_extended(encrypted.path()))?.len();
        #[cfg(test)]
        self.step(Step::Checked)?;
        // The last chance.
        if cancel.is_cancelled() {
            return Err(EncryptError::Cancelled);
        }
        self.start_finish();
        Ok(size)
    }

    /// One pass over the archive.
    fn encrypt_job<'a>(
        &'a self,
        bytes: u64,
        shown: &'a str,
        cancel: &'a CancellationToken,
    ) -> Job<'a> {
        Job {
            progress: self.progress.again(bytes, 1),
            shown,
            retry: &self.request.options.retry_locked,
            cancel,
        }
    }

    /// Ends a backup that is not encrypted. The plain archive stays, unless the user
    /// cancelled and does not want it.
    fn stop_encryption(
        mut self,
        stop: EncryptError,
        encrypted: Option<Owned>,
        manifest: BackupManifest,
    ) -> BackupError {
        let mut left = Vec::new();
        left.extend(self.leave_temp());
        if let Some(mut encrypted) = encrypted {
            if let Err(e) = encrypted.remove() {
                left.push((encrypted.path().to_path_buf(), e));
            }
        }
        let partial = self.partial.path().to_path_buf();
        let cause = match stop {
            EncryptError::Failed(source) => BackupError::NotEncrypted {
                partial,
                manifest: Box::new(manifest),
                source,
            },
            EncryptError::Cancelled if self.request.options.keep_partial_on_cancel => {
                BackupError::Cancelled {
                    partial: Some(partial),
                }
            }
            EncryptError::Cancelled => {
                if let Err(e) = self.partial.remove() {
                    left.push((partial, e));
                }
                BackupError::Cancelled { partial: None }
            }
        };
        with_left(cause, left)
    }

    /// Writes `<name>.README.txt`. The backup is good without it, so a failure is only
    /// reported.
    fn write_instructions(&self, number: u32, ctx: &BackupContext) {
        let write = |path: PathBuf| -> io::Result<()> {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            let mut out = options.open(to_extended(&path))?;
            // Removed again if it cannot be written.
            let mut file = Owned::new(path, Kind::File, &ctx.env, &ctx.events);
            let written = out
                .write_all(instructions().as_bytes())
                .and_then(|()| out.sync_all());
            drop(out);
            if written.is_ok() {
                file.keep();
            }
            written
        };
        if let Err(e) = write(self.names.instructions(number)) {
            // Nobody listening is not an error.
            let _ = ctx.events.send(Event::Log {
                level: LogLevel::Warn,
                message: format!(
                    "the instructions for decrypting the backup could not be written: {e}"
                ),
            });
        }
    }

    #[cfg(test)]
    fn step(&mut self, step: Step) -> io::Result<()> {
        match &mut self.on_step {
            Some(hook) => hook(step),
            None => Ok(()),
        }
    }
}

/// The text for Notepad on any Windows: with a BOM and CRLF.
fn instructions() -> String {
    let mut text = String::from('\u{feff}');
    for line in INSTRUCTIONS.lines() {
        text.push_str(line);
        text.push_str("\r\n");
    }
    text
}
