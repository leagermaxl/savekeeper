//! Programs, Wi-Fi networks and drivers (SPEC-13 §4.5): what winget, `netsh` and `pnputil` do
//! for a restore.
//!
//! - No program gets a file or an argument from the backup. The content is checked, and the
//!   program gets the path of a new file in [`work`], which is removed afterwards.
//! - One package, network or driver that fails does not stop the others.
//! - Nothing of this is undone by a rollback. The journal says what was started: a record stays
//!   `pending` if a part of it may be done.

pub(super) mod access;
pub(super) mod drivers;
pub(super) mod programs;
pub(super) mod results;
pub(super) mod wifi;
pub(super) mod work;

#[cfg(test)]
pub(super) mod tests;

use std::io;
use std::path::PathBuf;

use sk_core::model::FindingId;
use sk_core::privacy::MessageCleaner;
use sk_system::ExportError;

use super::journal::{Journal, JournalAction, JournalRecord, JournalStatus, RecordId};
use super::report::{RestoreErrorCode, RestoreIssue, RestoreReport};
use super::stop::Stop;
use super::RestoreContext;
use crate::{OpenedBackup, RestoreError};
use access::SystemAccess;
use work::Work;

/// What one of the steps works with.
pub(super) struct Step<'a> {
    pub backup: &'a OpenedBackup,
    pub ctx: &'a RestoreContext<'a>,
    pub access: &'a dyn SystemAccess,
    pub work: &'a mut Work,
    pub journal: &'a mut Journal,
    pub report: &'a mut RestoreReport,
}

/// What a step is about, for the journal and the report.
#[derive(Clone, Copy)]
struct Item<'a> {
    finding: &'a FindingId,
    /// `archive_path` of its file.
    entry: Option<&'a str>,
    /// Identifier of the package or name of the network.
    target: &'a str,
}

impl Step<'_> {
    fn check_cancel(&self) -> Result<(), Stop> {
        match self.ctx.cancel.is_cancelled() {
            true => Err(Stop::Cancelled),
            false => Ok(()),
        }
    }

    /// Notes that `item` is started.
    fn start(&mut self, action: JournalAction, item: Item<'_>) -> Result<RecordId, Stop> {
        let record = JournalRecord {
            action,
            status: JournalStatus::Pending,
            finding_id: Some(item.finding.clone()),
            entry: item.entry.map(str::to_owned),
            target: PathBuf::from(item.target),
            temp: None,
            backup_copy: None,
            backup_blake3: None,
            size: None,
            blake3: None,
            code: None,
        };
        self.journal.add(&record).map_err(Stop::Journal)
    }

    fn done(&mut self, n: RecordId) -> Result<(), Stop> {
        self.journal.done(n).map_err(Stop::Journal)
    }

    /// Notes that nothing has changed.
    fn unchanged(&mut self, n: RecordId, code: Option<RestoreErrorCode>) -> Result<(), Stop> {
        self.journal.failed(n, code).map_err(Stop::Journal)
    }

    /// Adds `item` to the errors of the report.
    fn fail(&mut self, item: Item<'_>, code: RestoreErrorCode, message: &str) {
        self.report.add_not_restored(item.finding, code);
        self.note(item, code, message);
    }

    /// Adds an error that does not keep `item` from being restored.
    fn note(&mut self, item: Item<'_>, code: RestoreErrorCode, message: &str) {
        self.report.add_error(RestoreIssue {
            code,
            finding_id: Some(item.finding.clone()),
            entry: item.entry.map(str::to_owned),
            target: Some(item.target.to_owned()),
            message: MessageCleaner::new(self.ctx.env).clean(message),
            processes: Vec::new(),
            not_saved_reason: None,
        });
    }
}

/// The code of a program that did not run to its end.
fn tool_code(e: &ExportError, otherwise: RestoreErrorCode) -> RestoreErrorCode {
    match e {
        ExportError::Timeout => RestoreErrorCode::ToolTimeout,
        ExportError::Cancelled => RestoreErrorCode::Cancelled,
        ExportError::Io(_) => RestoreErrorCode::ToolMissing,
        _ => otherwise,
    }
}

/// The only error of the backup that ends a restore is that it is gone.
fn gone(e: RestoreError) -> Stop {
    Stop::Backup(match e {
        RestoreError::Io { source, .. } => source,
        e => io::Error::other(e.to_string()),
    })
}
