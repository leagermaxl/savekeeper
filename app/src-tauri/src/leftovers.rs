//! The unfinished backups the page knows about: only these may be shown in Explorer or deleted
//! (SPEC-11 §4.1). The page names one by its text, the path itself stays here.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use sk_backup::{BackupEstimate, EstimateWarning};

/// Paths from the last `estimate_backup`.
#[derive(Default)]
pub struct Leftovers(Mutex<Known>);

#[derive(Default)]
struct Known {
    /// Estimates started so far.
    started: u64,
    /// The estimate `paths` are from.
    from: u64,
    paths: Vec<PathBuf>,
}

/// An estimate that has started. The one that started last counts, not the slowest one.
#[derive(Debug, Clone, Copy)]
pub struct Ticket(u64);

impl Leftovers {
    /// An estimate starts.
    pub fn begin(&self) -> Ticket {
        let mut known = self.lock();
        known.started += 1;
        Ticket(known.started)
    }

    /// That estimate has ended; `None` if it failed.
    pub fn end(&self, ticket: Ticket, estimate: Option<&BackupEstimate>) {
        let mut known = self.lock();
        if ticket.0 < known.from {
            return;
        }
        known.from = ticket.0;
        let warnings = estimate.map_or(&[][..], |estimate| &estimate.warnings);
        known.paths = warnings
            .iter()
            .filter_map(|warning| match warning {
                EstimateWarning::StalePartial { path, .. } => Some(path.clone()),
                _ => None,
            })
            .collect();
    }

    /// The path the page calls `name`. `None` if there is no such one, or if two look the same
    /// to the page because their names are not valid Unicode.
    pub fn find(&self, name: &str) -> Option<PathBuf> {
        let known = self.lock();
        let mut same = known.paths.iter().filter(|p| p.to_string_lossy() == name);
        same.next().filter(|_| same.next().is_none()).cloned()
    }

    /// It was deleted.
    pub fn forget(&self, path: &Path) {
        self.lock().paths.retain(|known| known != path);
    }

    fn lock(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use sk_backup::FsKind;

    use super::*;

    fn estimate(path: &str) -> BackupEstimate {
        BackupEstimate {
            total_bytes: 0,
            file_count: 0,
            estimated_archive_bytes: 0,
            free_bytes: 0,
            fs_kind: FsKind::Ntfs,
            largest_file_bytes: None,
            blockers: vec![],
            warnings: vec![
                EstimateWarning::LargeSelection,
                EstimateWarning::StalePartial {
                    path: path.into(),
                    modified: None,
                    bytes: None,
                },
            ],
        }
    }

    #[test]
    fn a_late_answer_of_an_older_estimate_does_not_count() {
        let leftovers = Leftovers::default();
        let (old, new) = (leftovers.begin(), leftovers.begin());
        leftovers.end(new, Some(&estimate("new")));
        leftovers.end(old, Some(&estimate("old")));
        assert_eq!(leftovers.find("old"), None);
        assert_eq!(leftovers.find("new"), Some("new".into()));
    }

    #[test]
    fn the_paths_change_with_every_estimate() {
        let leftovers = Leftovers::default();
        assert_eq!(leftovers.find(""), None);
        leftovers.end(leftovers.begin(), Some(&estimate("a")));
        // Until the next one has ended they are still on the screen.
        let next = leftovers.begin();
        assert_eq!(leftovers.find("a"), Some("a".into()));
        leftovers.end(next, None);
        assert_eq!(leftovers.find("a"), None);

        leftovers.end(leftovers.begin(), Some(&estimate("b")));
        leftovers.forget(Path::new("b"));
        assert_eq!(leftovers.find("b"), None);
    }
}
