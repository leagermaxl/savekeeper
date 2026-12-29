//! Undoes the files step of a restore (SPEC-13 §4.3 "Откат", FR-13-15, FR-13-19).
//!
//! - Only a file with exactly the restored content is deleted or replaced. A changed one stays,
//!   and so does the old file that it has replaced.
//! - What is done is decided by what is on the disk. So a rollback that was stopped, or has
//!   crashed, is finished by calling it again.
//! - At every moment an old file is in its own folder or in the one for old files.

mod held;
pub(super) mod marks;
mod undo;

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sk_core::events::Event;
use sk_core::path::to_extended;
use sk_core::privacy::{redact_path, MessageCleaner};
use sk_core::template::PathTemplate;
use time::OffsetDateTime;
use uuid::Uuid;

use super::journal::{JournalAction, JournalRecord, JournalStatus, RestoreLog, RESTORES};
use super::outcome::{holders, LOCKERS_BATCH, STEP_BYTES};
use super::report::{RestoreErrorCode, RestoreIssue, RestoreReport};
use super::{run::write_report, RestoreContext, SyncFile};
use crate::mapping::{Guard, LocalDisk};
use crate::plan::hash::Hasher;
use crate::RestoreError;
use marks::{Mark, Marks, OpenLines};
use undo::{Halt, Undone};

/// Result of [`rollback_files`]. The numbers include what earlier calls for this restore did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackReport {
    /// How it ended.
    pub status: RollbackStatus,
    /// Old files that are back.
    pub restored: u64,
    /// Restored files that are deleted; without folders and those that an old file replaced.
    pub deleted: u64,
    /// Files that stay because they were changed after the restore, or are in the way of an old
    /// file. Absolute paths, for the user.
    pub kept_changed: Vec<PathBuf>,
    /// Number of files and folders that could not be undone.
    pub failed: u64,
    /// The first [`RestoreReport::SHOWN`] of them.
    pub errors: Vec<RestoreIssue>,
}

/// How a rollback ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RollbackStatus {
    /// It runs, or the program ended in the middle of it.
    Running,
    /// Nothing is left to do: another call changes nothing.
    Finished,
    /// Something could not be undone; another call tries it again.
    Incomplete,
    /// The user stopped it; another call goes on.
    Cancelled,
}

/// The rollback in the report of its restore: `restores/<restore_id>.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RollbackSummary {
    /// How it ended. The restore is undone if this is [`RollbackStatus::Finished`].
    pub status: RollbackStatus,
    /// End; `None` while it runs, and after a crash.
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub finished_at: Option<OffsetDateTime>,
    /// [`RollbackReport::restored`].
    pub restored: u64,
    /// [`RollbackReport::deleted`].
    pub deleted: u64,
    /// Number of the changed files that stay.
    pub kept_changed: u64,
    /// [`RollbackReport::failed`].
    pub failed: u64,
}

/// What tests replace.
struct Tools<'a> {
    /// Moves a file on its volume, but never replaces one.
    rename: &'a dyn Fn(&Path, &Path) -> io::Result<()>,
    /// Deletes an open file or empty folder.
    remove: &'a dyn Fn(&File, &Path) -> io::Result<()>,
    open_marks: OpenLines<'a>,
    sync: SyncFile<'a>,
}

/// Puts the files back as they were before the restore `log`: deletes the ones it has created
/// and returns the ones it has replaced. The backup is not needed.
///
/// A file that was changed after the restore stays (FR-13-19). One that cannot be undone does
/// not stop the others. Call this again after a crash, a stop or errors: it goes on. After
/// [`RollbackStatus::Finished`] another call changes nothing.
///
/// An error means that nothing was changed. The restore must not run any more. Registry keys are
/// undone by [`rollback_registry`](crate::rollback_registry). Programs, Wi-Fi profiles and
/// drivers are not touched.
///
/// This blocks for long: call it on a thread for blocking work.
pub async fn rollback_files(
    log: &RestoreLog,
    ctx: &RestoreContext<'_>,
) -> Result<RollbackReport, RestoreError> {
    rollback_with(log, ctx, &TOOLS)
}

const TOOLS: Tools<'static> = Tools {
    rename: &sk_core::fs::rename_new,
    remove: &sk_core::fs::remove_open,
    open_marks: &marks::open_file,
    sync: &File::sync_all,
};

fn rollback_with(
    log: &RestoreLog,
    ctx: &RestoreContext<'_>,
    tools: &Tools<'_>,
) -> Result<RollbackReport, RestoreError> {
    if !log.report.is_of(ctx.env) {
        return Err(RestoreError::OtherComputer);
    }
    let id = log.report.restore_id;
    let dir = ctx.data_dir.join(RESTORES);
    let path = dir.join(format!("{id}.rollback.jsonl"));
    let marks = Marks::read(path.clone(), tools.open_marks)
        .map_err(|source| RestoreError::Journal { path, source })?;
    let report_path = dir.join(format!("{id}.json"));
    // `log` may have been read before an earlier rollback.
    let mut report = read_report(&report_path, id).unwrap_or_else(|| log.report.clone());
    let mut rollback = Rollback {
        log,
        ctx,
        tools,
        guard: Guard::new(ctx.env, &LocalDisk),
        own: to_extended(&dir).canonicalize().unwrap_or(dir),
        hasher: Hasher::new(&ctx.cancel),
        marks,
        kept: BTreeMap::new(),
        failed: 0,
        errors: Vec::new(),
        locked: Vec::new(),
        progress: Progress::new(ctx),
    };
    // Those of an earlier run stay in the result, also if this one is stopped before them.
    rollback.keep_marked();
    let earlier = report.rollback.map(|rollback| rollback.status);
    if earlier == Some(RollbackStatus::Finished) {
        return Ok(rollback.finish(RollbackStatus::Finished));
    }

    // This is what a crash leaves. A full disk is no reason to stop: this may free it.
    let summary = rollback.summary(RollbackStatus::Running, None);
    report.rollback = Some(summary);
    let _ = write_report(&report_path, &report, tools.sync);

    let status = match rollback.run() {
        false => RollbackStatus::Cancelled,
        true if rollback.failed > 0 => RollbackStatus::Incomplete,
        true => RollbackStatus::Finished,
    };
    let now = OffsetDateTime::now_utc();
    report.rollback = Some(rollback.summary(status, Some(now)));
    let written = write_report(&report_path, &report, tools.sync);
    let mut result = rollback.finish(status);
    if let Err(e) = written {
        // The files are as they should be, but nobody will know it.
        if status == RollbackStatus::Finished {
            result.status = RollbackStatus::Incomplete;
        }
        let issue = super::outcome::issue(ctx.env, RestoreErrorCode::JournalFailed, &e);
        result.errors.push(issue);
    }
    Ok(result)
}

pub(super) fn read_report(path: &Path, id: Uuid) -> Option<RestoreReport> {
    let json = fs::read(to_extended(path)).ok()?;
    let report: RestoreReport = serde_json::from_slice(&json).ok()?;
    (report.restore_id == id).then_some(report)
}

/// A running rollback.
struct Rollback<'a> {
    log: &'a RestoreLog,
    ctx: &'a RestoreContext<'a>,
    tools: &'a Tools<'a>,
    guard: Guard<'a>,
    /// The folder of the journals.
    own: PathBuf,
    hasher: Hasher<'a>,
    marks: Marks<'a>,
    /// Changed files, by the index of their record.
    kept: BTreeMap<usize, PathBuf>,
    failed: u64,
    errors: Vec<RestoreIssue>,
    /// Locked files, with their index in `errors`.
    locked: Vec<(usize, PathBuf)>,
    progress: Progress<'a>,
}

impl Rollback<'_> {
    /// `false` if the user has stopped it.
    fn run(&mut self) -> bool {
        let log = self.log;
        let is_open = |(n, record): &(usize, &JournalRecord)| {
            record.status != JournalStatus::Failed
                && !self.marks.get(*n).is_some_and(Mark::is_final)
        };
        // What was done last is undone first.
        let all = log.records.iter().enumerate().rev().filter(is_open);
        let (files, mut folders): (Vec<_>, Vec<_>) = all
            .filter(|(_, record)| {
                matches!(
                    record.action,
                    JournalAction::Create
                        | JournalAction::Rename
                        | JournalAction::Overwrite
                        | JournalAction::CreateDir
                )
            })
            .partition(|(_, record)| record.action != JournalAction::CreateDir);
        self.progress.start(files.iter().map(|(_, record)| *record));
        for (n, record) in files {
            if self.ctx.cancel.is_cancelled() {
                return false;
            }
            let result = self.undo_file(n, record);
            if !self.note(n, record, result) {
                return false;
            }
            self.progress.file_done(record);
        }
        // The files are gone, so now the folders may be empty, the inner ones first.
        folders.sort_by_key(|(_, record)| Reverse(record.target.components().count()));
        for (n, record) in folders {
            if self.ctx.cancel.is_cancelled() {
                return false;
            }
            let result = self.undo_folder(record);
            if !self.note(n, record, result) {
                return false;
            }
        }
        true
    }

    /// `false` if the user has stopped the rollback.
    fn note(&mut self, n: usize, record: &JournalRecord, result: Result<Undone, Halt>) -> bool {
        if !matches!(result, Err(Halt::Cancelled)) {
            self.kept.remove(&n);
        }
        match result {
            Ok(Undone::Restored) => self.marks.add(n, Mark::Restored),
            Ok(Undone::Deleted) => self.marks.add(n, Mark::Deleted),
            Ok(Undone::Nothing) => self.marks.add(n, Mark::Nothing),
            Ok(Undone::Stays) => {}
            Ok(Undone::Kept(path)) => {
                self.marks.add(n, Mark::Kept);
                self.kept.insert(n, path);
            }
            Err(Halt::Cancelled) => return false,
            Err(Halt::Failed(code, message)) => self.add_failed(record, code, &message),
            Err(Halt::Locked(path, message)) => {
                if self.errors.len() < RestoreReport::SHOWN {
                    self.locked.push((self.errors.len(), path));
                }
                self.add_failed(record, RestoreErrorCode::Locked, &message);
            }
        }
        true
    }

    fn add_failed(&mut self, record: &JournalRecord, code: RestoreErrorCode, message: &str) {
        self.failed += 1;
        if self.errors.len() < RestoreReport::SHOWN {
            let env = self.ctx.env;
            let target = PathTemplate::from_path(&record.target, env);
            self.errors.push(RestoreIssue {
                code,
                finding_id: record.finding_id.clone(),
                entry: record.entry.clone(),
                target: Some(target.as_str().to_owned()),
                message: MessageCleaner::new(env).clean(message),
                processes: Vec::new(),
                not_saved_reason: None,
            });
        }
    }

    /// The changed files that earlier runs have found.
    fn keep_marked(&mut self) {
        let records = self.log.records.iter().enumerate();
        let kept = records.filter(|(n, _)| self.marks.get(*n) == Some(Mark::Kept));
        self.kept = kept.map(|(n, r)| (n, r.target.clone())).collect();
    }

    /// Number of files with this mark.
    fn count(&self, mark: Mark) -> u64 {
        let records = self.log.records.iter().enumerate();
        let files = records.filter(|(n, record)| {
            record.action != JournalAction::CreateDir && self.marks.get(*n) == Some(mark)
        });
        files.count() as u64
    }

    fn summary(
        &self,
        status: RollbackStatus,
        finished_at: Option<OffsetDateTime>,
    ) -> RollbackSummary {
        RollbackSummary {
            status,
            finished_at,
            restored: self.count(Mark::Restored),
            deleted: self.count(Mark::Deleted),
            kept_changed: self.kept.len() as u64,
            failed: self.failed,
        }
    }

    fn finish(mut self, status: RollbackStatus) -> RollbackReport {
        for batch in self.locked.chunks(LOCKERS_BATCH) {
            if self.ctx.cancel.is_cancelled() {
                break;
            }
            let paths: Vec<PathBuf> = batch.iter().map(|(_, path)| path.clone()).collect();
            for ((index, _), processes) in batch.iter().zip(holders(&paths)) {
                if let Some(issue) = self.errors.get_mut(*index) {
                    issue.processes = processes;
                }
            }
        }
        RollbackReport {
            status,
            restored: self.count(Mark::Restored),
            deleted: self.count(Mark::Deleted),
            kept_changed: self.kept.into_values().collect(),
            failed: self.failed,
            errors: self.errors,
        }
    }
}

/// Counters of `Event::BackupProgress`.
struct Progress<'a> {
    ctx: &'a RestoreContext<'a>,
    files_total: u64,
    bytes_total: u64,
    files_done: u64,
    bytes_done: u64,
    /// Bytes of the current file that were reported.
    reported: u64,
}

impl<'a> Progress<'a> {
    fn new(ctx: &'a RestoreContext<'a>) -> Self {
        Self {
            ctx,
            files_total: 0,
            bytes_total: 0,
            files_done: 0,
            bytes_done: 0,
            reported: 0,
        }
    }

    fn start<'r>(&mut self, files: impl Iterator<Item = &'r JournalRecord>) {
        for record in files {
            self.files_total += 1;
            self.bytes_total = self.bytes_total.saturating_add(record.size.unwrap_or(0));
        }
    }

    /// `bytes` of the file are compared.
    fn in_file(&mut self, file: &Path, bytes: u64) {
        if bytes.saturating_sub(self.reported) >= STEP_BYTES {
            self.reported = bytes;
            self.send(file, bytes);
        }
    }

    fn file_done(&mut self, record: &JournalRecord) {
        self.reported = 0;
        self.files_done += 1;
        self.bytes_done = self.bytes_done.saturating_add(record.size.unwrap_or(0));
        self.send(&record.target, 0);
    }

    fn send(&self, file: &Path, in_file: u64) {
        let bytes_done = self.bytes_done.saturating_add(in_file);
        // Nobody listening is not an error.
        let _ = self.ctx.events.send(Event::BackupProgress {
            bytes_done,
            bytes_total: self.bytes_total.max(bytes_done),
            files_done: self.files_done,
            files_total: self.files_total,
            current: Some(redact_path(file, self.ctx.env)),
        });
    }
}

#[cfg(test)]
mod tests;
