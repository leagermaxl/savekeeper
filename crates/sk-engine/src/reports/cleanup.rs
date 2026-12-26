//! Removing old reports from `scans/` (SPEC-01 §4.8.1).
//!
//! This deletes files without asking, so it is limited to what [`super::save`] wrote for
//! the same computer and user:
//! - only `<scan_id>.json` with its `.summary.json` and `.selection.json`, and only
//!   regular files: never a folder, never a link or anything behind one;
//! - only a report whose content was read and names the same scan and the same owner.
//!   Reports of others on the same USB stick, without a tag, broken ones and those of a
//!   newer version are neither counted nor removed;
//! - never the report just written.

use std::cmp::Reverse;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::Path;

use serde::Deserialize;
use sk_core::model::ScanReport;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::{file, is_regular_file, scan_ids, REPORT, SELECTION, SUMMARY};

/// Number of reports of one owner kept in `scans/`.
pub(super) const KEEP_REPORTS: usize = 10;

/// A report is from the future if it is later than now by more than this. A clock some
/// hours ahead (two systems on one computer) must not cost the scan just made.
const AHEAD: Duration = Duration::days(1);

/// The fields of a report the cleanup decides by. The rest is skipped while reading, so
/// a large report does not get into memory.
#[derive(Deserialize)]
struct Header {
    schema_version: u32,
    scan_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    finished_at: OffsetDateTime,
    #[serde(default)]
    owner: Option<String>,
}

/// Keeps `current` and the newest other reports of its owner, [`KEEP_REPORTS`] in all.
/// Failures are only logged: the next cleanup tries again.
///
/// Reports from the future ([`AHEAD`]) rank as the oldest: the clock ran ahead and was
/// corrected, and otherwise each new scan would remove the one before it.
pub(super) fn remove_old(dir: &Path, current: &ScanReport) {
    let Some(owner) = current.owner.as_deref() else {
        return;
    };
    // `scans` that is a link leads to a folder that is not ours to clean.
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let mut ids = scan_ids(dir, REPORT);
    ids.retain(|id| *id != current.scan_id);
    if ids.len() < KEEP_REPORTS {
        return;
    }
    let mut old: Vec<Header> = ids
        .into_iter()
        .filter_map(|id| read_header(dir, id))
        .filter(|report| report.owner.as_deref() == Some(owner))
        .collect();
    // Not from the end of this scan: another SaveKeeper may have saved a report since.
    let future = OffsetDateTime::now_utc().max(current.finished_at) + AHEAD;
    old.sort_by_key(|report| {
        let ahead = report.finished_at > future;
        (ahead, Reverse(report.finished_at), report.scan_id)
    });
    for report in old.iter().skip(KEEP_REPORTS - 1) {
        if let Err(error) = remove(dir, report.scan_id) {
            tracing::warn!(%error, scan_id = %report.scan_id, "an old scan report is not removed");
        }
    }
}

/// `None` if it is not a report this version understands, or not the one its name says.
fn read_header(dir: &Path, id: Uuid) -> Option<Header> {
    let reader = BufReader::new(File::open(file(dir, id, REPORT)).ok()?);
    let header: Header = serde_json::from_reader(reader).ok()?;
    (header.scan_id == id && header.schema_version <= ScanReport::SCHEMA_VERSION).then_some(header)
}

/// Removes a report and its companions. The report goes last: after a failure or a crash
/// half way it is still there for the next cleanup, and no companion is left without it.
/// The summary goes first, so that the scan is not offered any more.
///
/// [`super::save_selection`] may write the selection again before the report is gone, so that
/// is removed once more at the end; if it comes even later, `save_selection` sees that there
/// is no report.
pub(super) fn remove(dir: &Path, id: Uuid) -> io::Result<()> {
    let files = [SUMMARY, SELECTION, REPORT].map(|suffix| file(dir, id, suffix));
    // Nothing is removed if one of the names is taken by something else.
    for path in &files {
        match std::fs::symlink_metadata(path) {
            Ok(_) if !is_regular_file(path) => {
                return Err(io::Error::other("not a regular file"));
            }
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    for path in &files {
        remove_file(path)?;
    }
    let selection = file(dir, id, SELECTION);
    if is_regular_file(&selection) {
        remove_file(&selection)?;
    }
    Ok(())
}

/// Removes a file that may be gone already: never was there, or somebody else removed it.
pub(super) fn remove_file(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}
