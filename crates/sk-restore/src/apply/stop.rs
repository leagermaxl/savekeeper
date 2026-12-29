//! What ends a restore before everything was tried.

use std::io;

use sk_core::env::Environment;

use super::outcome;
use super::report::{RestoreErrorCode, RestoreIssue};

/// Why the restore ends before all files were tried.
#[derive(Debug)]
pub(super) enum Stop {
    /// By the user.
    Cancelled,
    /// The backup is gone.
    Backup(io::Error),
    /// The journal cannot be written, so nothing may be changed any more.
    Journal(io::Error),
}

impl Stop {
    /// Why something was not tried.
    pub fn code(&self) -> RestoreErrorCode {
        match self {
            Self::Cancelled => RestoreErrorCode::Cancelled,
            Self::Backup(_) => RestoreErrorCode::BackupUnavailable,
            Self::Journal(_) => RestoreErrorCode::JournalFailed,
        }
    }

    pub fn issue(self, env: &Environment) -> Option<RestoreIssue> {
        let code = self.code();
        match self {
            Self::Cancelled => None,
            Self::Backup(e) | Self::Journal(e) => Some(outcome::issue(env, code, &e)),
        }
    }
}
