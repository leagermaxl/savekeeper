//! Opening a saved scan again: its report, and what the user selected in it
//! (SPEC-11 §4.1, §4.3).

use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use sk_core::model::{FindingId, ScanReport};
use uuid::Uuid;

use super::{cleanup, file, list_scans, write_json, REPORT, SELECTION};

#[cfg(test)]
#[path = "saved_tests.rs"]
mod tests;

/// The report `id` in `dir` (`DataDir::scans`). `None` if [`list_scans`] does not offer it to
/// `owner`: there is no such scan, or it belongs to somebody else. An error if it is offered
/// but damaged, unreadable or written by a newer version; the file stays as it is.
pub fn read_scan(dir: &Path, owner: &str, id: Uuid) -> io::Result<Option<ScanReport>> {
    if !list_scans(dir, owner).iter().any(|scan| scan.scan_id == id) {
        return Ok(None);
    }
    let json = match std::fs::read_to_string(file(dir, id, REPORT)) {
        Ok(json) => json,
        // Removed a moment ago by the cleanup of another scan.
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let report = ScanReport::from_json(&json).map_err(io::Error::other)?;
    // The summary may say something else than the report.
    let same = report.scan_id == id && report.owner.as_deref() == Some(owner);
    Ok(same.then_some(report))
}

/// The selection saved for the scan `id`; `None` if there is none, an error if it is damaged
/// or unreadable. It may have ids that the report does not have.
pub fn read_selection(dir: &Path, id: Uuid) -> io::Result<Option<BTreeSet<FindingId>>> {
    match std::fs::read(file(dir, id, SELECTION)) {
        Ok(json) => Ok(Some(serde_json::from_slice(&json)?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes the selection of the scan `id` atomically. None is left if the report is not there
/// any more: nobody would ever remove the file. If all of `dir` is gone (an unplugged drive),
/// that is an error.
pub fn save_selection(dir: &Path, id: Uuid, selection: &BTreeSet<FindingId>) -> io::Result<()> {
    if !has_report(dir, id)? {
        return Ok(());
    }
    let path = file(dir, id, SELECTION);
    write_json(&path, selection)?;
    // A cleanup may have removed the scan during the write. It looks for a selection after
    // the report is gone, this looks for the report after the selection is there: one of the
    // two sees the other.
    if !has_report(dir, id)? {
        cleanup::remove_file(&path)?;
    }
    Ok(())
}

fn has_report(dir: &Path, id: Uuid) -> io::Result<bool> {
    match std::fs::symlink_metadata(file(dir, id, REPORT)) {
        Ok(report) => Ok(report.is_file()),
        Err(error) if error.kind() == io::ErrorKind::NotFound && dir.is_dir() => Ok(false),
        Err(error) => Err(error),
    }
}
