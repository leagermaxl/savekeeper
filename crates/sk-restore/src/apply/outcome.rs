//! Counts what happened to the files (SPEC-13 §4.6) and reports the progress.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use sk_backup::{find_lockers, LockedProcess, ManifestEntry};
use sk_core::env::Environment;
use sk_core::events::{Event, EventSink};
use sk_core::model::FindingId;
use sk_core::privacy::{redact, MessageCleaner};
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;

use super::report::{
    FileCounts, NotRestored, RestoreErrorCode, RestoreIssue, RestoreReport, SkippedLink,
};
use crate::plan::ActionCount;
use crate::OpenedBackup;

/// Locked files checked for their processes between two checks of `cancel`.
pub(super) const LOCKERS_BATCH: usize = 16;
/// Bytes of one file between two progress events.
pub(super) const STEP_BYTES: u64 = 8 << 20;

/// The part of the report about files.
pub(super) struct Outcome<'a> {
    env: &'a Environment,
    cleaner: MessageCleaner,
    pub counts: FileCounts,
    not_restored: BTreeMap<(FindingId, RestoreErrorCode), NotRestored>,
    errors: Vec<RestoreIssue>,
    /// Locked files, with their index in `errors`.
    locked: Vec<(usize, PathBuf)>,
    links: Vec<SkippedLink>,
}

impl<'a> Outcome<'a> {
    pub fn new(env: &'a Environment) -> Self {
        Self {
            env,
            cleaner: MessageCleaner::new(env),
            counts: FileCounts::default(),
            not_restored: BTreeMap::new(),
            errors: Vec::new(),
            locked: Vec::new(),
            links: Vec::new(),
        }
    }

    /// Counts a file that is not restored. `processes`: names of the programs to close.
    pub fn add_failed(
        &mut self,
        entry: &ManifestEntry,
        target: &Path,
        code: RestoreErrorCode,
        message: &str,
        processes: &[String],
    ) {
        self.counts.failed += 1;
        let id = &entry.finding_id;
        self.add_not_restored(id, code, 1, processes);
        if self.errors.len() < RestoreReport::SHOWN {
            if code == RestoreErrorCode::Locked {
                self.locked.push((self.errors.len(), target.to_path_buf()));
            }
            self.errors.push(RestoreIssue {
                code,
                finding_id: Some(id.clone()),
                entry: Some(entry.archive_path.clone()),
                target: Some(self.template(target)),
                message: self.cleaner.clean(message),
                processes: Vec::new(),
                not_saved_reason: None,
            });
        }
    }

    /// Counts files of a finding that were not tried.
    pub fn add_not_tried(&mut self, id: &FindingId, code: RestoreErrorCode, files: u64) {
        self.counts.not_tried += files;
        self.add_not_restored(id, code, files, &[]);
    }

    fn add_not_restored(
        &mut self,
        id: &FindingId,
        code: RestoreErrorCode,
        files: u64,
        processes: &[String],
    ) {
        let all = self.not_restored.entry((id.clone(), code));
        let all = all.or_insert_with(|| NotRestored {
            finding_id: id.clone(),
            code,
            files: 0,
            processes: processes.to_vec(),
            not_saved_reason: None,
        });
        all.files += files;
    }

    /// Number of the files that were dealt with, whatever the result is.
    pub fn tried(&self) -> u64 {
        let all = &self.counts;
        all.created + all.overwritten + all.renamed + all.skipped + all.identical + all.failed
    }

    /// Lists a link of the backup.
    pub fn add_link(&mut self, entry: &ManifestEntry, target: &Path) {
        self.counts.links += 1;
        if self.links.len() < RestoreReport::SHOWN {
            self.links.push(SkippedLink {
                finding_id: entry.finding_id.clone(),
                target: self.template(target),
                link_target: entry.link_target.clone(),
            });
        }
    }

    fn template(&self, path: &Path) -> String {
        PathTemplate::from_path(path, self.env).as_str().to_owned()
    }

    /// Finds the processes that hold the locked files. Without them (Restart Manager failed,
    /// cancelled) the lists stay empty.
    fn find_lockers(&mut self, cancel: &CancellationToken) {
        for batch in self.locked.chunks(LOCKERS_BATCH) {
            if cancel.is_cancelled() {
                return;
            }
            let paths: Vec<PathBuf> = batch.iter().map(|(_, path)| path.clone()).collect();
            for ((index, _), processes) in batch.iter().zip(holders(&paths)) {
                let Some(issue) = self.errors.get_mut(*index) else {
                    continue;
                };
                issue.processes = processes;
                let id = issue.finding_id.clone();
                let all = id.and_then(|id| self.not_restored.get_mut(&(id, issue.code)));
                if let Some(all) = all {
                    let names = issue.processes.iter().map(|process| process.name.clone());
                    all.processes.extend(names.filter(|name| !name.is_empty()));
                    all.processes.sort();
                    all.processes.dedup();
                }
            }
        }
    }

    pub fn finish<'p>(
        mut self,
        report: &mut RestoreReport,
        old_files: impl Iterator<Item = &'p Path>,
        cancel: &CancellationToken,
    ) {
        self.find_lockers(cancel);
        report.restore_backup_dirs = old_files
            .map(|folder| self.template(&super::old_files::plain(folder)))
            .collect();
        report.files = self.counts;
        report.not_restored.extend(self.not_restored.into_values());
        report.sort_not_restored();
        report.errors.extend(self.errors);
        report.errors.truncate(RestoreReport::SHOWN);
        report.links = self.links;
    }
}

/// The processes that hold each of `paths`; nothing if they cannot be found out.
pub(super) fn holders(paths: &[PathBuf]) -> impl Iterator<Item = Vec<LockedProcess>> {
    let found = find_lockers(paths).unwrap_or_default().into_iter();
    found.map(|(_, processes)| {
        let processes = processes.into_iter().map(|process| LockedProcess {
            name: process.name,
            pid: process.pid,
            app_name: process.app_name,
        });
        processes.collect()
    })
}

/// An issue of the whole restore.
pub(super) fn issue(env: &Environment, code: RestoreErrorCode, error: &io::Error) -> RestoreIssue {
    RestoreIssue {
        code,
        finding_id: None,
        entry: None,
        target: None,
        message: MessageCleaner::new(env).clean(&error.to_string()),
        processes: Vec::new(),
        not_saved_reason: None,
    }
}

/// The running programs of every finding, by the names in the backup (FR-13-14).
pub(super) fn running(
    backup: &OpenedBackup,
    env: &Environment,
) -> BTreeMap<FindingId, Vec<String>> {
    let names = env.running_processes.iter().map(|name| name.to_lowercase());
    let names: BTreeSet<String> = names.collect();
    let findings = backup.manifest.findings.iter();
    findings
        .filter_map(|finding| {
            let own = finding.app.as_ref()?.process_names.iter();
            let own: BTreeSet<String> = own.map(|name| name.to_lowercase()).collect();
            let running: Vec<String> = own.intersection(&names).cloned().collect();
            (!running.is_empty()).then(|| (finding.id.clone(), running))
        })
        .collect()
}

/// Counters of `Event::BackupProgress`. Events are not throttled here.
pub(super) struct Progress<'a> {
    env: &'a Environment,
    events: EventSink,
    total: ActionCount,
    done: ActionCount,
    /// Bytes of the current file that were reported.
    reported: u64,
}

impl<'a> Progress<'a> {
    pub fn new(env: &'a Environment, events: EventSink, total: ActionCount) -> Self {
        Self {
            env,
            events,
            total,
            done: ActionCount::default(),
            reported: 0,
        }
    }

    /// The file has `bytes` so far.
    pub fn in_file(&mut self, entry: &ManifestEntry, bytes: u64) {
        if bytes.saturating_sub(self.reported) >= STEP_BYTES {
            self.reported = bytes;
            self.send(entry, bytes);
        }
    }

    /// The file is restored, or it is known that it cannot be.
    pub fn file_done(&mut self, entry: &ManifestEntry) {
        self.reported = 0;
        self.done.files += 1;
        self.done.bytes = self.done.bytes.saturating_add(entry.size);
        self.send(entry, 0);
    }

    /// The plan may be outdated: done never exceeds the total.
    fn send(&self, entry: &ManifestEntry, in_file: u64) {
        let bytes_done = self.done.bytes.saturating_add(in_file);
        // Nobody listening is not an error.
        let _ = self.events.send(Event::BackupProgress {
            bytes_done,
            bytes_total: self.total.bytes.max(bytes_done),
            files_done: self.done.files,
            files_total: self.total.files.max(self.done.files),
            current: Some(redact(entry.source.as_str(), self.env)),
        });
    }
}
