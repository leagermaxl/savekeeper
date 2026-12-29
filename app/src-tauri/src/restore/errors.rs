//! Errors of a restore for the page (SPEC-13 §4.7). Their texts name nothing of the backup: it
//! is untrusted. The details go to the log.

use std::io::{self, ErrorKind};

use sk_restore::RestoreError;

use crate::error::CmdError;

/// `ERROR_NOT_READY`: the medium was removed.
const NOT_READY: i32 = 21;

/// Why the backup was not opened: a row of the table of errors.
pub fn not_opened(error: &RestoreError) -> CmdError {
    match error {
        RestoreError::PassphraseRequired => CmdError::new("restore_passphrase_required"),
        RestoreError::BadPassphrase => CmdError::new("restore_bad_passphrase"),
        RestoreError::NewerSchema { .. } => CmdError::new("restore_newer_backup"),
        RestoreError::NotABackup { .. } => CmdError::new("restore_not_a_backup"),
        RestoreError::Untrusted { .. } => CmdError::new("restore_unsafe"),
        RestoreError::Io { source, .. } if is_gone(source) => {
            CmdError::new("restore_backup_missing")
        }
        RestoreError::Cancelled => CmdError::new("cancelled"),
        _ => CmdError::new("restore_damaged"),
    }
}

/// Why there is no plan, or why nothing was installed, of a backup that is open.
pub fn failed(error: &RestoreError) -> CmdError {
    match error {
        RestoreError::Cancelled => CmdError::new("cancelled"),
        RestoreError::Io { .. } => CmdError::new("restore_backup_gone"),
        RestoreError::Journal { source, .. } => journal(&source.to_string()),
        RestoreError::Untrusted { .. } => CmdError::new("restore_unsafe"),
        RestoreError::Damaged { .. } | RestoreError::MissingInArchive { .. } => {
            CmdError::new("restore_damaged")
        }
        _ => CmdError::new("scan_internal"),
    }
}

/// The record of what is done could not be written.
pub fn journal(error: &str) -> CmdError {
    CmdError::new("restore_journal_failed").with_arg("error", error)
}

/// A crash of something that ran in the background.
pub fn crashed(error: impl std::fmt::Display) -> CmdError {
    tracing::error!(%error, "a part of the restore crashed");
    CmdError::new("scan_internal")
}

fn is_gone(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::HostUnreachable
    ) || cfg!(windows) && error.raw_os_error() == Some(NOT_READY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io(error: io::Error) -> RestoreError {
        RestoreError::Io {
            path: "E:/secret.zip".into(),
            source: error,
        }
    }

    #[test]
    fn every_row_of_the_table_has_a_code() {
        let path = || "E:/secret.zip".into();
        let archive_path = || "../evil".to_owned();
        for (error, code) in [
            (
                RestoreError::PassphraseRequired,
                "restore_passphrase_required",
            ),
            (RestoreError::BadPassphrase, "restore_bad_passphrase"),
            (
                RestoreError::NewerSchema {
                    found: 9,
                    supported: 1,
                },
                "restore_newer_backup",
            ),
            (
                RestoreError::NotABackup { path: path() },
                "restore_not_a_backup",
            ),
            (
                RestoreError::Damaged {
                    path: path(),
                    reason: "list".to_owned(),
                },
                "restore_damaged",
            ),
            (
                RestoreError::MissingInArchive {
                    archive_path: archive_path(),
                },
                "restore_damaged",
            ),
            (
                RestoreError::Untrusted {
                    archive_path: archive_path(),
                },
                "restore_unsafe",
            ),
            (io(ErrorKind::NotFound.into()), "restore_backup_missing"),
            (io(ErrorKind::PermissionDenied.into()), "restore_damaged"),
            (RestoreError::Cancelled, "cancelled"),
        ] {
            // Without arguments: nothing of the backup gets into the text.
            assert_eq!(not_opened(&error), CmdError::new(code), "{error}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_removed_flash_drive_is_not_damage() {
        let error = io(io::Error::from_raw_os_error(NOT_READY));
        assert_eq!(not_opened(&error).code, "restore_backup_missing");
    }

    #[test]
    fn errors_of_an_open_backup() {
        let gone = io(ErrorKind::NotFound.into());
        assert_eq!(failed(&gone).code, "restore_backup_gone");
        let journal = RestoreError::Journal {
            path: "D:/data".into(),
            source: io::Error::other("full"),
        };
        assert_eq!(failed(&journal).args["error"], "full");
        assert_eq!(failed(&RestoreError::Cancelled).code, "cancelled");
        assert_eq!(failed(&RestoreError::OtherComputer).code, "scan_internal");
    }
}
