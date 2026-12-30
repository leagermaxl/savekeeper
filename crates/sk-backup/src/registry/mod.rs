//! Registry phase of a backup (SPEC-10 §4.3, step 2): writes the selected
//! `Target::Registry` findings into the container as `registry/<id>.reg`.
//!
//! A key with its subkeys is exported by `reg.exe`
//! ([`sk_system::export_registry`]) into a temporary file, which is then
//! copied into the container and removed. `reg.exe` cannot export a key
//! without its subkeys, so those findings are read through [`RegistryReader`]
//! ([`sk_system::reg_values_file`]) and need no temporary file. The registry
//! is only read (principle P1). A key that cannot be exported is recorded and
//! the phase goes on (principle P7); only cancellation and a failed write to
//! the container stop it.

use std::collections::BTreeSet;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use sk_core::events::BackupPhase;
use sk_core::model::{Finding, FindingId, RegHive, Target};
use sk_core::registry::{normalize_key, KeyState, RegistryReader};
use sk_core::CancellationToken;
use sk_system::{export_registry, reg_values_file, ExportError};
use time::OffsetDateTime;

use crate::archive_path::registry_path;
use crate::files::{by_importance, rejection, FilesError, FilesState, Progress};
use crate::sink::{ArchiveSink, SinkEntry, SinkError};
use crate::source::HashingReader;
use crate::{ErrorCode, ExportFile, ManifestError};

/// Exports a key with all its subkeys to a `.reg` file; replaced in tests.
#[async_trait]
pub(crate) trait BranchExporter: Send + Sync {
    /// Writes `hive\key` to `out_file`, replacing it. `false` if something is not in it.
    async fn export(
        &self,
        hive: RegHive,
        key: &str,
        out_file: &Path,
        cancel: &CancellationToken,
    ) -> Result<bool, ExportError>;
}

/// `reg.exe export` (SPEC-06 §4.5).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RegExe;

#[async_trait]
impl BranchExporter for RegExe {
    async fn export(
        &self,
        hive: RegHive,
        key: &str,
        out_file: &Path,
        cancel: &CancellationToken,
    ) -> Result<bool, ExportError> {
        let branch = export_registry(hive, key, out_file, cancel).await?;
        Ok(branch.is_whole)
    }
}

/// The registry phase and what it works with.
pub(crate) struct RegistryPhase<'a> {
    /// Reads the keys saved without subkeys and tells why an export failed.
    pub registry: &'a dyn RegistryReader,
    /// Exports the keys saved with subkeys.
    pub branches: &'a dyn BranchExporter,
    /// Existing folder for temporary files, owned by the caller. Every file
    /// the phase creates there is new and removed again. `reg.exe` does not
    /// take a plain path over `MAX_PATH`: pass a short or an extended one (`\\?\`).
    pub temp_dir: &'a Path,
    /// Cancellation of the backup.
    pub cancel: &'a CancellationToken,
    /// The container.
    pub sink: &'a mut dyn ArchiveSink,
    /// Progress of the backup.
    pub progress: &'a mut Progress,
    /// Result, shared with the file phase.
    pub state: &'a mut FilesState,
}

impl RegistryPhase<'_> {
    /// Writes the selected registry findings of `findings`, the most important
    /// first.
    ///
    /// On an error the finding being written is marked `interrupted`, and the
    /// findings after it are missing in [`FilesState::findings`].
    pub async fn run(
        &mut self,
        findings: &[Finding],
        selection: &BTreeSet<FindingId>,
    ) -> Result<(), FilesError> {
        let mut selected: Vec<&Finding> = findings
            .iter()
            .filter(|f| selection.contains(&f.id) && matches!(f.target, Target::Registry { .. }))
            .collect();
        selected.sort_by(|a, b| by_importance(a, b));
        if !selected.is_empty() && !self.cancel.is_cancelled() {
            self.progress.phase(BackupPhase::Registry);
        }
        for finding in selected {
            let Target::Registry {
                hive,
                key,
                recursive,
            } = &finding.target
            else {
                continue;
            };
            if self.cancel.is_cancelled() {
                return Err(FilesError::Cancelled);
            }
            let id = &finding.id;
            self.state.outcome(id);
            let result = if *recursive {
                self.write_branch(id, *hive, key).await
            } else {
                self.write_reg_values(id, *hive, key)
            };
            if let Err(stop) = result {
                self.state.outcome(id).interrupted = true;
                return Err(stop);
            }
        }
        Ok(())
    }

    /// `recursive = true`: the key with its subkeys, through `reg.exe`.
    async fn write_branch(
        &mut self,
        id: &FindingId,
        hive: RegHive,
        key: &str,
    ) -> Result<(), FilesError> {
        let temp = match TempFile::create(self.temp_dir, id) {
            Ok(temp) => temp,
            Err(e) => {
                self.error(id, ErrorCode::Io, format!("no temporary file: {e}"));
                return Ok(());
            }
        };
        let exported = self
            .branches
            .export(hive, key, &temp.path, self.cancel)
            .await;
        let is_whole = match exported {
            Ok(is_whole) => is_whole,
            Err(e) => return self.export_error(id, hive, key, &e),
        };
        let opened = File::open(&temp.path).and_then(|file| {
            let size = file.metadata()?.len();
            Ok((file, size))
        });
        // `file` is dropped before `temp`, which can then be removed.
        match opened {
            Ok((mut file, size)) => self.write(id, hive, key, &mut file, size)?,
            Err(e) => self.error(id, ErrorCode::Io, e.to_string()),
        }
        self.check_whole(id, hive, key, is_whole);
        Ok(())
    }

    /// Records that the saved file of the key does not have everything.
    fn check_whole(&mut self, id: &FindingId, hive: RegHive, key: &str, is_whole: bool) {
        if !is_whole && self.state.registry.contains_key(id) {
            let message = incomplete(&display(hive, key));
            self.error(id, ErrorCode::Incomplete, message);
        }
    }

    /// `recursive = false`: the values of the key alone, in the same format.
    fn write_reg_values(
        &mut self,
        id: &FindingId,
        hive: RegHive,
        key: &str,
    ) -> Result<(), FilesError> {
        match reg_values_file(self.registry, hive, key) {
            Ok(values) => {
                let size = values.content.len() as u64;
                self.write(id, hive, key, &mut values.content.as_slice(), size)?;
                self.check_whole(id, hive, key, values.is_whole);
                Ok(())
            }
            Err(e) => self.export_error(id, hive, key, &e),
        }
    }

    /// Copies the `.reg` file `content` into the container.
    fn write(
        &mut self,
        id: &FindingId,
        hive: RegHive,
        key: &str,
        content: &mut dyn Read,
        size: u64,
    ) -> Result<(), FilesError> {
        let archive_path = registry_path(id);
        let mut content = HashingReader::new(content);
        let written = self.sink.add_file(
            &SinkEntry {
                archive_path: &archive_path,
                size_hint: size,
                mtime: Some(OffsetDateTime::now_utc()),
                ctime: None,
                attributes: &[],
                last: false,
            },
            &mut content,
            self.cancel,
        );
        match written {
            Ok(_) => {}
            Err(SinkError::Source(e)) => {
                self.error(id, ErrorCode::Io, e.to_string());
                return Ok(());
            }
            Err(e) => {
                let message = rejection(e)?;
                self.error(id, ErrorCode::NameInvalid, message);
                return Ok(());
            }
        }
        let hashed = content.finish();
        let outcome = self.state.outcome(id);
        outcome.files += 1;
        outcome.bytes += hashed.bytes;
        self.state.registry.insert(
            id.clone(),
            ExportFile {
                archive_path,
                original_name: None,
                size: hashed.bytes,
                blake3: hashed.blake3,
            },
        );
        self.progress.file_done(hashed.bytes, &display(hive, key));
        Ok(())
    }

    /// Records a key that was not exported; `Err` if the phase must stop.
    fn export_error(
        &mut self,
        id: &FindingId,
        hive: RegHive,
        key: &str,
        e: &ExportError,
    ) -> Result<(), FilesError> {
        let code = match e {
            ExportError::Cancelled => return Err(FilesError::Cancelled),
            ExportError::NotAvailable => {
                // Nothing to save, like a finding without files (§5).
                self.state.outcome(id).empty = true;
                self.error(
                    id,
                    ErrorCode::NotFound,
                    "the registry key does not exist".to_owned(),
                );
                return Ok(());
            }
            // `reg.exe` tells the reason only as localized text.
            _ if self.registry.key_state(hive, key) == KeyState::AccessDenied => {
                ErrorCode::AccessDenied
            }
            ExportError::Io(_) => ErrorCode::Io,
            ExportError::NeedsElevation
            | ExportError::Timeout
            | ExportError::ProcessFailed { .. } => ErrorCode::ExportFailed,
        };
        self.error(id, code, e.to_string());
        Ok(())
    }

    fn error(&mut self, id: &FindingId, code: ErrorCode, message: String) {
        self.state.outcome(id).errors += 1;
        self.state.errors.push(ManifestError {
            finding_id: Some(id.clone()),
            source: None,
            code,
            message,
        });
    }
}

/// The message of [`ErrorCode::Incomplete`] about `key`, `HKCU\…`.
pub(crate) fn incomplete(key: &str) -> String {
    format!("{key} is saved incompletely: some of its values or subkeys are missing")
}

/// `HKCU\<key>`: the key in progress events and messages.
fn display(hive: RegHive, key: &str) -> String {
    let hive = match hive {
        RegHive::Hkcu => "HKCU",
        RegHive::Hklm => "HKLM",
    };
    format!("{hive}\\{}", normalize_key(key))
}

/// A temporary file created by the phase; removed on drop, also when the
/// backup is dropped while `reg.exe` runs.
#[derive(Debug)]
struct TempFile {
    path: PathBuf,
}

impl TempFile {
    /// Creates `<id>.reg` in `dir`, or `<id>-2.reg`, … if the name is taken: a
    /// file of someone else is neither overwritten nor removed.
    fn create(dir: &Path, id: &FindingId) -> io::Result<Self> {
        let mut name = format!("{}.reg", id.as_str());
        let mut n = 2u32;
        loop {
            let path = dir.join(&name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Ok(Self { path }),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                    name = format!("{}-{n}.reg", id.as_str());
                    n += 1;
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        // Cannot be reported from here; the folder belongs to the caller, who
        // removes it with whatever is left.
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod test_util;
#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
mod win_tests;
