//! Another attempt for the locked files (FR-10-06): the user has closed the programs.

use sk_core::events::BackupPhase;

use super::{FilePhase, FilesError, LockedFile};

/// Result of [`retry_locked`](crate::retry_locked).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub struct RetryOutcome {
    /// Files that are saved now.
    pub saved: u64,
    /// Files that are still locked.
    pub locked: u64,
    /// Files that could not be saved for another reason, e.g. deleted since; they are in
    /// `errors[]` of the manifest.
    pub failed: u64,
}

impl FilePhase<'_> {
    /// Tries every file of `state.locked` once more.
    ///
    /// On an error the files that were not saved stay in `state.locked`.
    pub fn retry_locked(&mut self) -> Result<RetryOutcome, FilesError> {
        let files_before = self.saved_files();
        let waiting = std::mem::take(&mut self.state.locked);
        let total = waiting.len() as u64;
        if total > 0 && !self.cancel.is_cancelled() {
            self.progress.phase(BackupPhase::Files);
        }
        let mut result = Ok(());
        for file in waiting {
            if result.is_err() {
                self.state.locked.push(file);
                continue;
            }
            // Counted again if it is still locked.
            self.count_locked(&file, |n| n.saturating_sub(1));
            result = self.save_file(file.job.clone());
            if result.is_err() {
                self.count_locked(&file, |n| n + 1);
                self.state.locked.push(file);
            }
        }
        // Also after a stop: the entries belong to the kept `.partial`.
        let flushed = self.log.flush().map_err(FilesError::Target);
        result.and(flushed)?;
        self.find_lockers(0);
        let saved = self.saved_files() - files_before;
        let locked = self.state.locked.len() as u64;
        Ok(RetryOutcome {
            saved,
            locked,
            failed: total - saved - locked,
        })
    }

    fn count_locked(&mut self, file: &LockedFile, change: fn(u64) -> u64) {
        let outcome = self.state.outcome(&file.job.finding);
        outcome.locked = change(outcome.locked);
    }

    fn saved_files(&self) -> u64 {
        self.state.findings.values().map(|o| o.files).sum()
    }
}
