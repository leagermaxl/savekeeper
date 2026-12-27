//! The registry step of a restore (SPEC-13 §4.4): saves the values that are there, then imports
//! the ones of the backup.
//!
//! - What `reg.exe` imports is a new file made from the checked content, not the one of the
//!   backup, and nobody can change it meanwhile.
//! - Before that the old values and the journal are on the disk. A key that cannot be saved is
//!   not written to.
//! - Both files stay in `restores/<restore_id>/registry`: the rollback needs them.

pub(super) mod access;
pub(super) mod files;
pub(super) mod rollback;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};
use std::io::ErrorKind;
use std::path::PathBuf;

use sk_backup::{ManifestFinding, ManifestTarget};
use sk_core::model::{FindingId, RegHive};
use sk_core::privacy::MessageCleaner;
use sk_system::ExportError;

use super::files::Stop;
use super::journal::{Journal, JournalAction, JournalRecord, JournalStatus, RecordId};
use super::outcome;
use super::report::{NotRestored, RegistryCounts, RestoreErrorCode, RestoreIssue, RestoreReport};
use super::retry::code_of;
use super::{RestoreContext, SyncFile};
use crate::plan::registry::{key_of, load};
use crate::reg_file::{RegFile, Scope};
use crate::{OpenedBackup, RestoreError, RestorePlan};
use access::RegAccess;
use files::RegFiles;

/// Why a key is not restored; everything is as before, unless the message says otherwise.
struct Failure {
    code: RestoreErrorCode,
    message: String,
}

impl Failure {
    fn new(code: RestoreErrorCode, message: impl Into<String>) -> Self {
        let message = message.into();
        Self { code, message }
    }
}

enum Halt {
    Failed(Failure),
    Stop(Stop),
}

impl From<Failure> for Halt {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

pub(super) struct RegistryPhase<'a> {
    pub backup: &'a OpenedBackup,
    pub ctx: &'a RestoreContext<'a>,
    pub access: &'a dyn RegAccess,
    pub sync: SyncFile<'a>,
    pub files: RegFiles,
    pub journal: Journal,
    pub counts: RegistryCounts,
    pub not_restored: Vec<NotRestored>,
    pub errors: Vec<RestoreIssue>,
}

impl RegistryPhase<'_> {
    /// Restores the keys of `plan`. After an earlier `stop` it only lists them.
    pub fn run(&mut self, plan: &RestorePlan, stop: Option<&Stop>) -> Result<(), Stop> {
        let backup = self.backup;
        let mut ids = HashSet::new();
        let saved = backup.manifest.findings.iter();
        // As in the plan, the first of two findings with one identifier counts.
        let saved: BTreeMap<&FindingId, &ManifestFinding> = saved
            .filter(|finding| ids.insert(&finding.id))
            .map(|finding| (&finding.id, finding))
            .collect();
        let findings = plan
            .findings
            .iter()
            .filter_map(|f| saved.get(&f.id).copied());
        let mut findings = findings.filter(|finding| {
            let is_registry = matches!(finding.target, ManifestTarget::Registry { .. });
            // The backup could not save a key without a file.
            is_registry && (finding.archive_path.is_some() || is_blocked(finding))
        });
        if let Some(stop) = stop {
            self.skip(findings, stop_code(stop));
            return Ok(());
        }
        let running = outcome::running(self.backup, self.ctx.env);
        while let Some(finding) = findings.next() {
            if is_blocked(finding) {
                self.skip(std::iter::once(finding), RestoreErrorCode::InvalidPath);
                continue;
            }
            let before = self.counts.tried();
            let result = match self.ctx.cancel.is_cancelled() {
                true => Err(Halt::Stop(Stop::Cancelled)),
                false => self.restore(finding, running.contains_key(&finding.id)),
            };
            let stop = match result {
                Ok(()) => continue,
                Err(Halt::Stop(stop)) => stop,
                Err(Halt::Failed(failure)) => {
                    let processes = match failure.code {
                        RestoreErrorCode::AppRunning => running.get(&finding.id),
                        _ => None,
                    };
                    let processes = processes.cloned().unwrap_or_default();
                    match self.fail(finding, failure, processes) {
                        Ok(()) => continue,
                        Err(e) => Stop::Journal(e),
                    }
                }
            };
            let is_open = self.counts.tried() == before;
            let rest = is_open.then_some(finding).into_iter().chain(findings);
            self.skip(rest, stop_code(&stop));
            return Err(stop);
        }
        self.journal.sync().map_err(Stop::Journal)
    }

    /// Counts keys that are not tried.
    fn skip<'f>(
        &mut self,
        findings: impl Iterator<Item = &'f ManifestFinding>,
        code: RestoreErrorCode,
    ) {
        for finding in findings {
            let code = match key_of(finding) {
                Some(Err(reason)) => reason.into(),
                _ => code,
            };
            self.counts.not_tried += 1;
            self.add_not_restored(finding, code, Vec::new());
        }
    }

    fn restore(&mut self, finding: &ManifestFinding, is_running: bool) -> Result<(), Halt> {
        let (Some(Ok((key, recursive))), Some(archive_path)) =
            (key_of(finding), &finding.archive_path)
        else {
            return Ok(());
        };
        if is_running {
            return Err(Failure::new(RestoreErrorCode::AppRunning, "").into());
        }
        let scope = Scope {
            key: &key,
            recursive,
        };
        let wanted = match load(self.backup, finding, archive_path, scope) {
            Ok(Ok(file)) => file,
            Ok(Err(e)) => return Err(Failure::new(e.problem.into(), e.message).into()),
            Err(RestoreError::Io { source, .. }) => return Err(Halt::Stop(Stop::Backup(source))),
            Err(e) => return Err(Failure::new(RestoreErrorCode::Io, e.to_string()).into()),
        };
        let old = self.access.read(&wanted).map_err(|e| {
            let code = match e.kind() {
                ErrorKind::PermissionDenied => RestoreErrorCode::AccessDenied,
                _ => RestoreErrorCode::BackupCopyFailed,
            };
            Failure::new(code, e.to_string())
        })?;
        let target = PathBuf::from(format!(r"HKEY_CURRENT_USER\{key}"));
        let mut record = JournalRecord {
            action: JournalAction::Identical,
            status: JournalStatus::Done,
            finding_id: Some(finding.id.clone()),
            entry: Some(archive_path.clone()),
            target,
            temp: None,
            backup_copy: None,
            backup_blake3: None,
            size: None,
            blake3: None,
            code: None,
        };
        let journal = |e| Halt::Stop(Stop::Journal(e));
        if old.contains(&wanted) {
            self.journal.add(&record).map_err(journal)?;
            self.counts.identical += 1;
            return Ok(());
        }

        let Some(bytes) = wanted.to_bytes() else {
            let message = "a value has a line break in its name: reg.exe cannot import it";
            return Err(Failure::new(RestoreErrorCode::RegistryImportFailed, message).into());
        };
        let n = self.journal.next_id();
        self.files
            .create_dir()
            .map_err(|e| Failure::new(RestoreErrorCode::BackupCopyFailed, e.to_string()))?;
        let new = self.files.new_values(n);
        // Until it is closed, nobody can change the file.
        let _held = files::write_new(&new, &bytes, self.sync)
            .map_err(|e| Failure::new(code_of(&e), e.to_string()))?;
        if let Some((path, hash)) = self.save_old(n, &key, &old)? {
            record.backup_copy = Some(path);
            record.backup_blake3 = Some(hash);
        }
        record.action = JournalAction::ImportRegistry;
        record.status = JournalStatus::Pending;
        record.size = Some(bytes.len() as u64);
        record.blake3 = Some(blake3::hash(&bytes).to_hex().to_string());
        let n = self.journal.add(&record).map_err(journal)?;
        self.journal.sync().map_err(journal)?;
        match self.access.import(&new, &self.ctx.cancel) {
            Ok(()) if access::is_set(self.access, &wanted) => {
                self.counts.imported += 1;
                self.journal.done(n).map_err(journal)
            }
            Ok(()) => {
                // Such as one with a name that is too long for it. The record stays `pending`.
                let message = "reg.exe has not set all values";
                let failure = Failure::new(RestoreErrorCode::RegistryImportFailed, message);
                self.count_failed(finding, failure, Vec::new());
                Ok(())
            }
            Err(e) => {
                let (code, is_unchanged) = access::import_code(&e);
                if is_unchanged {
                    self.journal.failed(n, Some(code)).map_err(journal)?;
                }
                // Else the record stays `pending`: some values may be set.
                self.count_failed(finding, Failure::new(code, e.to_string()), Vec::new());
                match e {
                    ExportError::Cancelled => Err(Halt::Stop(Stop::Cancelled)),
                    _ => Ok(()),
                }
            }
        }
    }

    /// Saves `old`, which an import may replace, and returns the path and the hash of the file;
    /// `None` if none of the keys is there.
    fn save_old(
        &self,
        n: RecordId,
        key: &str,
        old: &RegFile,
    ) -> Result<Option<(PathBuf, String)>, Failure> {
        if old.is_empty() {
            return Ok(None);
        }
        let failed = |message: String| Failure::new(RestoreErrorCode::BackupCopyFailed, message);
        let bytes = old.to_bytes();
        // The rollback must be able to use it.
        let recursive = true;
        let is_usable = |bytes: &Vec<u8>| {
            let saved = RegFile::parse(bytes, Scope { key, recursive });
            saved.is_ok_and(|saved| saved == *old && !saved.has_links())
        };
        let bytes = bytes.filter(is_usable);
        let bytes = bytes.ok_or_else(|| failed("the values cannot be written".to_owned()))?;
        let path = self.files.old_values(n);
        files::write_new(&path, &bytes, self.sync).map_err(|e| failed(e.to_string()))?;
        let hash = blake3::hash(&bytes).to_hex().to_string();
        Ok(Some((self.files.relative(&path), hash)))
    }

    /// Notes a key that was not touched.
    fn fail(
        &mut self,
        finding: &ManifestFinding,
        failure: Failure,
        processes: Vec<String>,
    ) -> std::io::Result<()> {
        let record = JournalRecord {
            action: JournalAction::Fail,
            status: JournalStatus::Failed,
            finding_id: Some(finding.id.clone()),
            entry: finding.archive_path.clone(),
            target: PathBuf::from(display(finding)),
            temp: None,
            backup_copy: None,
            backup_blake3: None,
            size: None,
            blake3: None,
            code: Some(failure.code),
        };
        self.count_failed(finding, failure, processes);
        self.journal.add(&record).map(drop)
    }

    fn count_failed(
        &mut self,
        finding: &ManifestFinding,
        failure: Failure,
        processes: Vec<String>,
    ) {
        self.counts.failed += 1;
        let code = failure.code;
        self.errors.push(RestoreIssue {
            code,
            finding_id: Some(finding.id.clone()),
            entry: finding.archive_path.clone(),
            target: Some(display(finding)),
            message: MessageCleaner::new(self.ctx.env).clean(&failure.message),
            processes: Vec::new(),
        });
        self.add_not_restored(finding, code, processes);
    }

    fn add_not_restored(
        &mut self,
        finding: &ManifestFinding,
        code: RestoreErrorCode,
        processes: Vec<String>,
    ) {
        self.not_restored.push(NotRestored {
            finding_id: finding.id.clone(),
            code,
            files: 0,
            processes,
        });
    }

    /// Adds the keys to the `report`, which has the files already.
    pub fn finish(self, report: &mut RestoreReport) {
        report.registry = self.counts;
        report.not_restored.extend(self.not_restored);
        report.not_restored.sort_by(|a, b| {
            let key = |n: &NotRestored| (n.finding_id.clone(), n.code);
            key(a).cmp(&key(b))
        });
        report.errors.extend(self.errors);
        report.errors.truncate(RestoreReport::SHOWN);
    }
}

fn is_blocked(finding: &ManifestFinding) -> bool {
    matches!(key_of(finding), Some(Err(_)))
}

fn stop_code(stop: &Stop) -> RestoreErrorCode {
    match stop {
        Stop::Cancelled => RestoreErrorCode::Cancelled,
        Stop::Backup(_) => RestoreErrorCode::BackupUnavailable,
        Stop::Journal(_) => RestoreErrorCode::JournalFailed,
    }
}

/// `HKCU\Software\…`, for the user.
fn display(finding: &ManifestFinding) -> String {
    match &finding.target {
        ManifestTarget::Registry { hive, key, .. } => {
            let hive = match hive {
                RegHive::Hkcu => "HKCU",
                RegHive::Hklm => "HKLM",
            };
            format!(r"{hive}\{key}")
        }
        _ => String::new(),
    }
}
