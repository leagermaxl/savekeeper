//! Undoes the registry step of a restore (SPEC-13 §4.4), as far as it can be undone.
//!
//! - Old values return if the restored ones are still there. A value that was changed after the
//!   restore stays (FR-13-19). Keys and values that did not exist before are not deleted.
//! - What is done is decided by what is in the registry now. So a rollback that was stopped, or
//!   has crashed, is finished by calling it again.
//! - The files in the data folder are not trusted: hash, form and keys are checked again, and
//!   `reg.exe` gets a new file.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;

use sk_core::privacy::MessageCleaner;
use sk_system::ExportError;
use time::OffsetDateTime;

use super::super::journal::{
    JournalAction, JournalRecord, JournalStatus, RecordId, RestoreLog, RESTORES,
};
use super::super::outcome;
use super::super::report::{RestoreErrorCode, RestoreIssue, RestoreReport};
use super::super::retry::code_of;
use super::super::rollback::marks::{open_file, Mark, Marks, OpenLines};
use super::super::rollback::{read_report, RollbackStatus, RollbackSummary};
use super::super::{run::write_report, RestoreContext, SyncFile};
use super::access::{import_code, is_set, RegAccess, RegExe};
use super::files::{self, RegFiles};
use super::Failure;
use crate::reg_file::{check_key, undo, RegFile, Scope};
use crate::RestoreError;

/// Result of [`rollback_registry`]. The numbers include what earlier calls for this restore did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryRollbackReport {
    /// How it ended.
    pub status: RollbackStatus,
    /// Registry findings whose old values are all back; not those in `kept_changed`.
    pub restored: u64,
    /// Keys with values that stay because they were changed after the restore: `HKCU\…`,
    /// sorted.
    pub kept_changed: Vec<String>,
    /// The restore has added keys or values. They stay: a rollback does not delete anything
    /// from the registry.
    pub has_new: bool,
    /// Number of registry findings that could not be undone.
    pub failed: u64,
    /// The first [`RestoreReport::SHOWN`] of them.
    pub errors: Vec<RestoreIssue>,
}

/// Returns the registry values that the restore `log` has replaced. The backup is not needed.
///
/// A value that was changed after the restore stays. Keys and values that the restore has added
/// stay too ([`RegistryRollbackReport::has_new`]). A key that cannot be undone does not stop the
/// others. Call this again after a crash, a stop or errors: it goes on. After
/// [`RollbackStatus::Finished`] another call changes nothing.
///
/// An error means that nothing was changed. The restore must not run any more. It does not
/// matter whether [`rollback_files`](crate::rollback_files) is called before or after.
///
/// This blocks: call it on a thread for blocking work.
pub async fn rollback_registry(
    log: &RestoreLog,
    ctx: &RestoreContext<'_>,
) -> Result<RegistryRollbackReport, RestoreError> {
    rollback_with(log, ctx, &TOOLS)
}

/// What tests replace.
pub(in crate::apply) struct Tools<'a> {
    pub access: &'a dyn RegAccess,
    pub open_marks: OpenLines<'a>,
    pub sync: SyncFile<'a>,
}

const TOOLS: Tools<'static> = Tools {
    access: &RegExe,
    open_marks: &open_file,
    sync: &File::sync_all,
};

/// What became of one finding.
#[derive(Default)]
struct Undone {
    /// Old values were set. Else they are there already, or there were none.
    is_restored: bool,
    /// Keys with values that stay.
    changed: BTreeSet<String>,
}

enum Halt {
    Failed(Failure),
    Cancelled,
}

impl From<Failure> for Halt {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

pub(in crate::apply) fn rollback_with(
    log: &RestoreLog,
    ctx: &RestoreContext<'_>,
    tools: &Tools<'_>,
) -> Result<RegistryRollbackReport, RestoreError> {
    if !log.report.is_of(ctx.env) {
        return Err(RestoreError::OtherComputer);
    }
    let id = log.report.restore_id;
    let dir = ctx.data_dir.join(RESTORES);
    let path = dir.join(format!("{id}.registry-rollback.jsonl"));
    let marks = Marks::read(path.clone(), tools.open_marks)
        .map_err(|source| RestoreError::Journal { path, source })?;
    let report_path = dir.join(format!("{id}.json"));
    // `log` may have been read before an earlier rollback.
    let mut report = read_report(&report_path, id).unwrap_or_else(|| log.report.clone());
    let mut rollback = Rollback {
        ctx,
        tools,
        files: RegFiles::new(ctx.data_dir, id),
        marks,
        records: records(log),
        kept: BTreeSet::new(),
        failed: 0,
        errors: Vec::new(),
    };
    let earlier = report.registry_rollback.map(|rollback| rollback.status);
    if earlier == Some(RollbackStatus::Finished) {
        rollback.kept = report.registry_kept_changed.into_iter().collect();
        return Ok(rollback.finish(RollbackStatus::Finished));
    }

    let mut earlier_kept = report.registry_kept_changed.iter().cloned().collect();
    // This is what a crash leaves.
    report.registry_rollback = Some(rollback.summary(RollbackStatus::Running, None));
    let _ = write_report(&report_path, &report, tools.sync);
    let status = match rollback.run() {
        false => RollbackStatus::Cancelled,
        true if rollback.failed > 0 => RollbackStatus::Incomplete,
        true => RollbackStatus::Finished,
    };
    if status == RollbackStatus::Cancelled {
        // It has not looked at all of them again.
        rollback.kept.append(&mut earlier_kept);
    }
    let kept = rollback.kept.iter().cloned();
    report.registry_kept_changed = kept.collect();
    let now = OffsetDateTime::now_utc();
    report.registry_rollback = Some(rollback.summary(status, Some(now)));
    let written = write_report(&report_path, &report, tools.sync);
    let mut result = rollback.finish(status);
    if let Err(e) = written {
        // The values are as they should be, but nobody will know it.
        if status == RollbackStatus::Finished {
            result.status = RollbackStatus::Incomplete;
        }
        let issue = outcome::issue(ctx.env, RestoreErrorCode::JournalFailed, &e);
        result.errors.push(issue);
    }
    Ok(result)
}

/// The imports that were done, or maybe a part of them, with their index in the journal. The
/// last one is undone first.
fn records(log: &RestoreLog) -> Vec<(usize, &JournalRecord)> {
    let records = log.records.iter().enumerate().rev();
    records
        .filter(|(_, record)| {
            record.action == JournalAction::ImportRegistry && record.status != JournalStatus::Failed
        })
        .collect()
}

struct Rollback<'a> {
    ctx: &'a RestoreContext<'a>,
    tools: &'a Tools<'a>,
    files: RegFiles,
    marks: Marks<'a>,
    records: Vec<(usize, &'a JournalRecord)>,
    /// Changed keys.
    kept: BTreeSet<String>,
    failed: u64,
    errors: Vec<RestoreIssue>,
}

impl Rollback<'_> {
    /// `false` if the user has stopped it.
    fn run(&mut self) -> bool {
        for (n, record) in self.records.clone() {
            if self.marks.get(n).is_some_and(Mark::is_final) {
                continue;
            }
            if self.ctx.cancel.is_cancelled() {
                return false;
            }
            // A call before may have ended between the import and its mark.
            let was_returning = self.marks.get(n) == Some(Mark::Returning);
            match self.undo(n, record) {
                Ok(undone) => {
                    // A repeated rollback looks at the changed ones again.
                    let mark = match (
                        undone.changed.is_empty(),
                        undone.is_restored || was_returning,
                    ) {
                        (false, _) => Mark::Kept,
                        (true, true) => Mark::Restored,
                        (true, false) => Mark::Nothing,
                    };
                    self.marks.add(n, mark);
                    let changed = undone.changed.iter();
                    self.kept.extend(changed.map(|key| format!(r"HKCU\{key}")));
                }
                Err(Halt::Cancelled) => return false,
                Err(Halt::Failed(failure)) => self.add_failed(record, &failure),
            }
        }
        true
    }

    fn undo(&mut self, n: usize, record: &JournalRecord) -> Result<Undone, Halt> {
        let foreign = |message: &str| Failure::new(RestoreErrorCode::JournalFailed, message);
        let Some((old, restored)) = self.saved(n, record)? else {
            // The key was not there, so nothing returns.
            return Ok(Undone::default());
        };
        let now = self.tools.access.read(&restored);
        let undo = undo(&restored, &old, &now.map_err(|e| io_failure(&e))?);
        let undone = Undone {
            is_restored: !undo.import.is_empty(),
            changed: undo.changed,
        };
        if !undone.is_restored {
            return Ok(undone);
        }
        if undo.import.has_links() {
            return Err(foreign("a saved registry file makes a link").into());
        }
        let bytes = undo.import.to_bytes();
        let bytes = bytes.ok_or_else(|| foreign("a value has a line break in its name"))?;
        let file = self.files.write_undo(record_id(n), &bytes, self.tools.sync);
        let (path, _held) = file.map_err(|e| io_failure(&e))?;
        self.marks.add(n, Mark::Returning);
        match self.tools.access.import(&path, &self.ctx.cancel) {
            Ok(()) if is_set(self.tools.access, &undo.import) => Ok(undone),
            Ok(()) => {
                let message = "reg.exe has not set all values";
                Err(Failure::new(RestoreErrorCode::RegistryImportFailed, message).into())
            }
            Err(ExportError::Cancelled) => Err(Halt::Cancelled),
            Err(e) => Err(Failure::new(import_code(&e).0, e.to_string()).into()),
        }
    }

    /// The old values and the restored ones; `None` if the key was not there.
    fn saved(
        &self,
        n: usize,
        record: &JournalRecord,
    ) -> Result<Option<(RegFile, RegFile)>, Failure> {
        let Some(key) = key(record) else {
            let message = "a record has no key that a restore writes to";
            return Err(Failure::new(RestoreErrorCode::JournalFailed, message));
        };
        if record.backup_copy.is_none() {
            return Ok(None);
        }
        // The restore has written only what is in its scope.
        let scope = Scope {
            key: &key,
            recursive: true,
        };
        let n = record_id(n);
        let old = &record.backup_blake3;
        let old = read_checked(&self.files.old_values(n), old.as_deref(), scope)?;
        let restored = &record.blake3;
        let restored = read_checked(&self.files.new_values(n), restored.as_deref(), scope)?;
        Ok(Some((old, restored)))
    }

    fn add_failed(&mut self, record: &JournalRecord, failure: &Failure) {
        self.failed += 1;
        if self.errors.len() < RestoreReport::SHOWN {
            self.errors.push(RestoreIssue {
                code: failure.code,
                finding_id: record.finding_id.clone(),
                entry: record.entry.clone(),
                target: key(record).map(|key| format!(r"HKCU\{key}")),
                message: MessageCleaner::new(self.ctx.env).clean(&failure.message),
                processes: Vec::new(),
                not_saved_reason: None,
            });
        }
    }

    /// Whether the restore has added something, as its files say.
    fn has_new(&self) -> bool {
        let mut records = self.records.iter();
        records.any(|(n, record)| match self.saved(*n, record) {
            Ok(Some((old, restored))) => restored.adds_to(&old),
            Ok(None) => true,
            Err(_) => false,
        })
    }

    fn restored(&self) -> u64 {
        let records = self.records.iter();
        let restored = records.filter(|(n, _)| self.marks.get(*n) == Some(Mark::Restored));
        restored.count() as u64
    }

    fn summary(
        &self,
        status: RollbackStatus,
        finished_at: Option<OffsetDateTime>,
    ) -> RollbackSummary {
        RollbackSummary {
            status,
            finished_at,
            restored: self.restored(),
            deleted: 0,
            kept_changed: self.kept.len() as u64,
            failed: self.failed,
        }
    }

    fn finish(self, status: RollbackStatus) -> RegistryRollbackReport {
        RegistryRollbackReport {
            status,
            restored: self.restored(),
            has_new: self.has_new(),
            kept_changed: self.kept.into_iter().collect(),
            failed: self.failed,
            errors: self.errors,
        }
    }
}

/// Records are numbered from 1.
fn record_id(index: usize) -> RecordId {
    index as RecordId + 1
}

/// The key of a record, below the hive, if a restore may write to it.
fn key(record: &JournalRecord) -> Option<String> {
    let target = record.target.to_str()?;
    check_key(target.strip_prefix(r"HKEY_CURRENT_USER\")?).ok()
}

/// Reads a file of the restore.
fn read_checked(path: &Path, hash: Option<&str>, scope: Scope<'_>) -> Result<RegFile, Failure> {
    let bytes = files::read(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => Failure::new(RestoreErrorCode::OldFileMissing, e.to_string()),
        _ => io_failure(&e),
    })?;
    let changed = || {
        let message = "a saved registry file was changed";
        Failure::new(RestoreErrorCode::JournalFailed, message)
    };
    if hash != Some(blake3::hash(&bytes).to_hex().as_str()) {
        return Err(changed());
    }
    let file = RegFile::parse(&bytes, scope).ok();
    file.ok_or_else(changed)
}

fn io_failure(e: &io::Error) -> Failure {
    Failure::new(code_of(e), e.to_string())
}
