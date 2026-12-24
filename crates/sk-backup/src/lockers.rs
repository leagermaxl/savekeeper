//! Processes that hold locked files (SPEC-10 §4.5, FR-10-06): a safe wrapper
//! over [`sk_core::win::restart_manager`].
//!
//! SaveKeeper only names these processes and never closes them.

use std::io;
use std::path::PathBuf;

use sk_core::win::restart_manager::{processes_using, RmAppType, RmProcess};

/// Paths checked in one Restart Manager session (§4.5).
const BATCH: usize = 64;

/// A process that holds a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockingProcess {
    /// Process id.
    pub pid: u32,
    /// Executable name, e.g. `chrome.exe`; empty if the process has already exited.
    pub name: String,
    /// Application name from Restart Manager (`strAppName`).
    pub app_name: String,
    /// Kind of the application.
    pub app_type: RmAppType,
}

impl From<RmProcess> for LockingProcess {
    fn from(process: RmProcess) -> Self {
        Self {
            pid: process.pid,
            name: process.name,
            app_name: process.app_name,
            app_type: process.app_type,
        }
    }
}

/// Restart Manager could not list the processes.
#[derive(Debug, thiserror::Error)]
#[error("cannot list the processes holding files: {source}")]
pub struct RmError {
    /// The OS error.
    #[from]
    pub source: io::Error,
}

/// Finds the processes that hold each of `paths` (absolute file paths).
///
/// The result has one item per path, in the same order; the list is empty if no process
/// holds the file. Outside Windows all lists are empty.
pub fn find_lockers(paths: &[PathBuf]) -> Result<Vec<(PathBuf, Vec<LockingProcess>)>, RmError> {
    Ok(find_with(paths, processes_using)?)
}

/// [`find_lockers`] over any source of processes.
///
/// Restart Manager lists the processes of a whole session, not of a file. So a batch is
/// checked in one session first, and only if somebody holds it, each path in its own.
fn find_with(
    paths: &[PathBuf],
    mut query: impl FnMut(&[PathBuf]) -> io::Result<Vec<RmProcess>>,
) -> io::Result<Vec<(PathBuf, Vec<LockingProcess>)>> {
    let mut found = Vec::with_capacity(paths.len());
    for batch in paths.chunks(BATCH) {
        let batch_is_held = !query(batch)?.is_empty();
        for path in batch {
            let processes = if batch_is_held {
                query(std::slice::from_ref(path))?
            } else {
                Vec::new()
            };
            let processes = processes.into_iter().map(LockingProcess::from).collect();
            found.push((path.clone(), processes));
        }
    }
    Ok(found)
}

#[cfg(test)]
#[path = "lockers_tests.rs"]
mod tests;
