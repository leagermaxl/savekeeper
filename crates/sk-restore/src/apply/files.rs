//! Goes through the files of a plan and decides on each one again (SPEC-13 §4.3, §5).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use sk_backup::{EntryKind, ManifestEntry};
use sk_core::env::Environment;
use sk_core::model::FindingId;
use sk_core::path::to_extended;
use uuid::Uuid;

use super::journal::{Journal, JournalAction, JournalRecord, JournalStatus, RecordId, RESTORES};
use super::old_files::{plain, OldFiles};
use super::outcome::{self, Outcome, Progress};
use super::report::{RestoreErrorCode, RestoreIssue, RestoreReport};
use super::temp::TempFile;
use super::{RestoreContext, Tools};
use crate::mapping::{self, Guard, LocalDisk};
use crate::plan::claims::{restored_name, Key};
use crate::plan::decide::{Content, Decision, Resolution};
use crate::plan::hash::Hasher;
use crate::plan::{
    ConflictKind, ConflictStrategy, FileAction, PlanStatus, PlanWarning, Step, MAX_NAMES,
};
use crate::{OpenedBackup, RestorePlan};

/// How often a file is looked at again because something has changed.
const MAX_CHANGES: u32 = 5;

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
    pub fn issue(self, env: &Environment) -> Option<RestoreIssue> {
        let (code, error) = match self {
            Self::Cancelled => return None,
            Self::Backup(e) => (RestoreErrorCode::BackupUnavailable, e),
            Self::Journal(e) => (RestoreErrorCode::JournalFailed, e),
        };
        Some(outcome::issue(env, code, &error))
    }
}

/// A file or an empty folder to restore.
#[derive(Clone, Copy)]
pub(super) struct Job<'a> {
    pub entry: &'a ManifestEntry,
    step: &'a Step,
    /// Its place.
    target: &'a Path,
}

/// The order in which files are restored: the ones that rely on others come later.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    /// Files that have a place of their own.
    Own,
    /// The same content is there, or another entry of the backup brings it. If that one is
    /// damaged, these are written instead.
    Identical,
    /// They get another name, or their content is kept under another name already.
    Beside,
}

impl Pass {
    fn of(step: &Step) -> Self {
        let kind = step.conflict.map(|(kind, _)| kind);
        match step.action {
            FileAction::Create | FileAction::Overwrite | FileAction::Skip => Self::Own,
            FileAction::SkipIdentical if kind == Some(ConflictKind::Identical) => Self::Identical,
            FileAction::SkipIdentical | FileAction::Rename(_) => Self::Beside,
        }
    }
}

/// How writing a file ended.
pub(super) enum Written {
    Done,
    /// The place is not as it was when the decision was made.
    Changed,
    /// The place is as it was.
    Failed(RestoreErrorCode, String),
    /// The old file is moved away and could not be moved back.
    OldFileMoved(String),
}

/// A file that is being restored: its record in the journal and the checked content.
#[derive(Default)]
pub(super) struct Draft {
    pub record: Option<RecordId>,
    pub temp: Option<TempFile>,
    /// The temporary file is on the disk, not only in the memory of Windows.
    pub is_synced: bool,
    /// It has its times and attributes.
    pub has_metadata: bool,
}

/// The files step of a restore.
pub(super) struct FilePhase<'a> {
    pub backup: &'a OpenedBackup,
    pub plan: &'a RestorePlan,
    /// Entries that were dealt with, by their index.
    pub tried: HashSet<usize>,
    pub ctx: &'a RestoreContext<'a>,
    pub tools: &'a Tools<'a>,
    pub guard: Guard<'a>,
    /// Folders of SaveKeeper itself: the backup and the journals.
    pub own: Vec<PathBuf>,
    pub journal: Journal,
    pub old_files: OldFiles<'a>,
    pub hasher: Hasher<'a>,
    /// Running programs of findings.
    pub running: BTreeMap<FindingId, Vec<String>>,
    /// Volumes without enough space.
    pub full: Vec<PathBuf>,
    /// What this restore has written.
    pub written: HashMap<Key, Option<Content>>,
    pub outcome: Outcome<'a>,
    pub progress: Progress<'a>,
    /// Start of the name of a temporary file if the name of the file is too long.
    pub short_name: String,
}

impl<'a> FilePhase<'a> {
    pub fn new(
        backup: &'a OpenedBackup,
        plan: &'a RestorePlan,
        ctx: &'a RestoreContext<'a>,
        tools: &'a Tools<'a>,
        journal: Journal,
        old_files: OldFiles<'a>,
        id: Uuid,
    ) -> Self {
        let own = [backup.path().to_path_buf(), ctx.data_dir.join(RESTORES)];
        let own = own.map(|path| to_extended(&path).canonicalize().unwrap_or(path));
        let full = plan.warnings.iter().filter_map(|warning| match warning {
            PlanWarning::InsufficientSpace { volume, .. } => Some(volume.clone()),
            _ => None,
        });
        Self {
            backup,
            plan,
            tried: HashSet::new(),
            ctx,
            tools,
            guard: Guard::new(ctx.env, &LocalDisk),
            own: own.into(),
            journal,
            old_files,
            hasher: Hasher::new(&ctx.cancel),
            running: outcome::running(backup, ctx.env),
            full: full.collect(),
            written: HashMap::new(),
            outcome: Outcome::new(ctx.env),
            progress: Progress::new(ctx.env, ctx.events.clone(), plan.totals.actions.written()),
            short_name: id.simple().to_string(),
        }
    }

    /// Restores all files. Whatever ends it, [`finish`](Self::finish) knows what was done.
    pub fn run(&mut self) -> Result<(), Stop> {
        self.add_unplaced();
        let result = self.restore_all();
        if let Err(stop) = &result {
            self.add_unreached(stop);
        }
        result
    }

    fn restore_all(&mut self) -> Result<(), Stop> {
        let entries = &self.backup.manifest.entries;
        let findings: Vec<_> = self
            .plan
            .findings
            .iter()
            .filter(|finding| matches!(finding.status, PlanStatus::Ready | PlanStatus::Corrupted))
            .filter_map(|finding| Some((finding, finding.target_root.as_deref()?)))
            .collect();
        self.add_links(&findings.iter().map(|(f, root)| (&f.id, *root)).collect());
        // Entries that wait for the last pass.
        let mut later = Vec::new();
        for pass in [Pass::Own, Pass::Identical] {
            for (finding, root) in &findings {
                for planned in &finding.entries {
                    let Some(entry) = entries.get(planned.index) else {
                        continue;
                    };
                    let own = match &planned.result {
                        Ok(step) => Pass::of(step),
                        Err(_) => Pass::Own,
                    };
                    if own == Pass::Beside && pass == Pass::Own {
                        if let Ok(step) = &planned.result {
                            later.push((planned.index, entry, step, mapping::target(root, entry)));
                        }
                    }
                    if own != pass {
                        continue;
                    }
                    self.check_cancel()?;
                    let target = mapping::target(root, entry);
                    match &planned.result {
                        Err(problem) => {
                            let mut draft = Draft::default();
                            self.track(planned.index, |phase| {
                                phase.fail(entry, &target, (*problem).into(), "", &mut draft)
                            })?;
                        }
                        Ok(step) => {
                            let target = &target;
                            let job = Job {
                                entry,
                                step,
                                target,
                            };
                            let is_restored = self.track(planned.index, |phase| {
                                phase.restore(job, finding.strategy)
                            })?;
                            if !is_restored {
                                later.push((planned.index, entry, step, target.clone()));
                            }
                        }
                    }
                }
            }
        }
        for (index, entry, step, target) in &later {
            self.check_cancel()?;
            let job = Job {
                entry,
                step,
                target,
            };
            self.track(*index, |phase| {
                match phase.restore(job, ConflictStrategy::Rename)? {
                    true => Ok(()),
                    false => phase.restore_beside(job),
                }
            })?;
        }
        self.journal.sync().map_err(Stop::Journal)
    }

    /// Runs `op` for the entry `index` and notes whether it was dealt with, also if a stop came
    /// after that.
    fn track<T>(
        &mut self,
        index: usize,
        op: impl FnOnce(&mut Self) -> Result<T, Stop>,
    ) -> Result<T, Stop> {
        let before = self.outcome.tried();
        let result = op(self);
        if self.outcome.tried() != before {
            self.tried.insert(index);
        }
        result
    }

    /// Fills the report and returns the journal for the next step.
    pub fn finish(self, report: &mut RestoreReport) -> Journal {
        let old_files = self.old_files.folders();
        self.outcome.finish(report, old_files, &self.ctx.cancel);
        self.journal
    }

    fn check_cancel(&self) -> Result<(), Stop> {
        match self.ctx.cancel.is_cancelled() {
            true => Err(Stop::Cancelled),
            false => Ok(()),
        }
    }

    /// Links are only listed.
    fn add_links(&mut self, roots: &BTreeMap<&FindingId, &Path>) {
        let entries = self.backup.manifest.entries.iter();
        for entry in entries.filter(|entry| entry.kind == EntryKind::Symlink) {
            if let Some(root) = roots.get(&entry.finding_id) {
                let target = mapping::target(root, entry);
                self.outcome.add_link(entry, &target);
            }
        }
    }

    /// Restores a file to its place. `false` if it needs another name.
    fn restore(&mut self, job: Job<'_>, strategy: ConflictStrategy) -> Result<bool, Stop> {
        let mut draft = Draft::default();
        let result = self.restore_at(job, job.target, strategy, false, &mut draft);
        self.close(draft, &result)?;
        result
    }

    /// Restores a file as `name (restored).ext`, unless its content is there under such a name.
    fn restore_beside(&mut self, job: Job<'_>) -> Result<(), Stop> {
        let mut draft = Draft::default();
        let result = self.try_names(job, &mut draft);
        self.close(draft, &result)?;
        result
    }

    fn try_names(&mut self, job: Job<'_>, draft: &mut Draft) -> Result<(), Stop> {
        let planned = match &job.step.action {
            FileAction::Rename(path) => Some(path.clone()),
            _ => None,
        };
        let is_dir = job.entry.kind == EntryKind::Dir;
        let name = job.target.file_name().unwrap_or(OsStr::new(""));
        let names = (1..=MAX_NAMES).map(|number| {
            job.target
                .with_file_name(restored_name(name, number, is_dir))
        });
        for path in planned.into_iter().chain(names) {
            self.check_cancel()?;
            if self.restore_at(job, &path, ConflictStrategy::Rename, true, draft)? {
                return Ok(());
            }
        }
        self.note(job, job.target, JournalAction::Skip, draft)
    }

    /// Restores a file to `target`. `false` if it needs another name.
    fn restore_at(
        &mut self,
        job: Job<'_>,
        target: &Path,
        strategy: ConflictStrategy,
        is_renamed: bool,
        draft: &mut Draft,
    ) -> Result<bool, Stop> {
        let entry = job.entry;
        for _ in 0..MAX_CHANGES {
            let (spot, real) = match self.look(target) {
                Ok(place) => place,
                Err(reason) => {
                    self.fail(entry, job.target, reason.into(), "", draft)?;
                    return Ok(true);
                }
            };
            let (decision, existing) = self.decide(entry, strategy, &spot, &real)?;
            let action = match decision {
                Decision::Create if is_renamed => JournalAction::Rename,
                Decision::Create => JournalAction::Create,
                Decision::Conflict(_, _, Resolution::Overwrite) => JournalAction::Overwrite,
                Decision::Conflict(_, _, Resolution::Rename) => return Ok(false),
                Decision::Conflict(_, _, Resolution::Skip) => {
                    self.note(job, target, JournalAction::Skip, draft)?;
                    return Ok(true);
                }
                Decision::Conflict(_, _, Resolution::SkipIdentical) => {
                    self.note(job, target, JournalAction::Identical, draft)?;
                    return Ok(true);
                }
            };
            let (code, message) = if let Some(code) = self.obstacle(entry, &spot) {
                (code, String::new())
            } else {
                match self.write(entry, action, &spot, &real, existing, draft)? {
                    Written::Done => return Ok(true),
                    Written::Changed => continue,
                    Written::Failed(code, message) => (code, message),
                    Written::OldFileMoved(message) => {
                        // The record stays `pending`: it is the way to the old file.
                        draft.record = None;
                        self.count_failed(
                            entry,
                            job.target,
                            RestoreErrorCode::OldFileMoved,
                            &message,
                        );
                        return Ok(true);
                    }
                }
            };
            self.fail(entry, job.target, code, &message, draft)?;
            return Ok(true);
        }
        let message = "something in its place changes all the time";
        self.fail(entry, job.target, RestoreErrorCode::Io, message, draft)?;
        Ok(true)
    }

    /// Notes a file that was not touched.
    fn note(
        &mut self,
        job: Job<'_>,
        target: &Path,
        action: JournalAction,
        draft: &mut Draft,
    ) -> Result<(), Stop> {
        self.drop_draft(draft, None)?;
        let record = record(job.entry, action, JournalStatus::Done, target);
        self.journal.add(&record).map_err(Stop::Journal)?;
        match action {
            JournalAction::Skip => self.outcome.counts.skipped += 1,
            _ => self.outcome.counts.identical += 1,
        }
        if !matches!(
            job.step.action,
            FileAction::Skip | FileAction::SkipIdentical
        ) {
            self.progress.file_done(job.entry);
        }
        Ok(())
    }

    /// Notes a file that cannot be restored; the place is as it was.
    fn fail(
        &mut self,
        entry: &ManifestEntry,
        target: &Path,
        code: RestoreErrorCode,
        message: &str,
        draft: &mut Draft,
    ) -> Result<(), Stop> {
        self.count_failed(entry, target, code, message);
        if draft.record.is_some() {
            return self.drop_draft(draft, Some(code));
        }
        let mut record = record(entry, JournalAction::Fail, JournalStatus::Failed, target);
        record.code = Some(code);
        self.journal.add(&record).map_err(Stop::Journal)?;
        Ok(())
    }

    fn count_failed(
        &mut self,
        entry: &ManifestEntry,
        target: &Path,
        code: RestoreErrorCode,
        message: &str,
    ) {
        let processes = match code {
            RestoreErrorCode::AppRunning => self.running.get(&entry.finding_id),
            _ => None,
        };
        let processes = processes.map(Vec::as_slice).unwrap_or_default();
        self.outcome
            .add_failed(entry, target, code, message, processes);
        self.progress.file_done(entry);
    }

    /// Gives up a file that was started: removes the temporary file and ends the record. If
    /// the file is still there, the record stays `pending`, because it has its path.
    fn drop_draft(
        &mut self,
        draft: &mut Draft,
        code: Option<RestoreErrorCode>,
    ) -> Result<(), Stop> {
        let is_clean = draft.temp.take().is_none_or(TempFile::remove);
        match draft.record.take() {
            Some(n) if is_clean => self.journal.failed(n, code).map_err(Stop::Journal),
            _ => Ok(()),
        }
    }

    /// Ends what a stop has left. A journal that failed is not written any more: after a half
    /// line nothing may follow.
    fn close<T>(&mut self, mut draft: Draft, result: &Result<T, Stop>) -> Result<(), Stop> {
        match result {
            Err(Stop::Journal(_)) => Ok(()),
            _ => self.drop_draft(&mut draft, None),
        }
    }
}

/// A record about `entry`; `target` may have the `\\?\` prefix.
pub(super) fn record(
    entry: &ManifestEntry,
    action: JournalAction,
    status: JournalStatus,
    target: &Path,
) -> JournalRecord {
    JournalRecord {
        action,
        status,
        finding_id: Some(entry.finding_id.clone()),
        entry: Some(entry.archive_path.clone()),
        target: PathBuf::from(plain(target).to_string_lossy().into_owned()),
        temp: None,
        backup_copy: None,
        backup_blake3: None,
        size: None,
        blake3: None,
        code: None,
    }
}
