//! Reports saved in `scans/` and their summaries (SPEC-01 §4.4, §4.8.1).

mod cleanup;
mod saved;
#[cfg(test)]
mod tests;

use std::cmp::Reverse;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sk_core::model::ScanReport;
use time::OffsetDateTime;
use uuid::Uuid;

pub use saved::{read_scan, read_selection, save_selection};

const REPORT: &str = ".json";
const SUMMARY: &str = ".summary.json";
const SELECTION: &str = ".selection.json";

/// A summary has about 200 bytes; a larger file is not one and is not read.
const MAX_SUMMARY_BYTES: u64 = 64 * 1024;

/// What the start screen shows of a saved report (`scans/<scan_id>.summary.json`), so
/// that the report, which can have tens of megabytes, is not read for that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct ScanSummary {
    /// Scan identifier: the report is `<scan_id>.json`.
    pub scan_id: Uuid,
    /// Scan end.
    #[serde(with = "time::serde::rfc3339")]
    pub finished_at: OffsetDateTime,
    /// Number of findings.
    pub findings: u32,
    /// `ScanReport::owner`.
    #[serde(default)]
    pub owner: Option<String>,
}

impl ScanSummary {
    fn of(report: &ScanReport) -> Self {
        Self {
            scan_id: report.scan_id,
            finished_at: report.finished_at,
            findings: u32::try_from(report.findings.len()).unwrap_or(u32::MAX),
            owner: report.owner.clone(),
        }
    }
}

/// The saved scans of `owner` (`Environment::owner_tag`) in `dir` (`DataDir::scans`),
/// newest first. Reads only the summaries. Scans of others, without a tag, with a broken
/// summary, without a summary or without a report are left out.
pub fn list_scans(dir: &Path, owner: &str) -> Vec<ScanSummary> {
    let mut scans: Vec<ScanSummary> = scan_ids(dir, SUMMARY)
        .into_iter()
        .filter_map(|id| read_summary(dir, id))
        .filter(|s| s.owner.as_deref() == Some(owner))
        .filter(|s| is_regular_file(&file(dir, s.scan_id, REPORT)))
        .collect();
    scans.sort_by_key(|s| (Reverse(s.finished_at), s.scan_id));
    scans
}

/// Writes `<dir>/<scan_id>.json` and then its summary, each atomically, and removes old
/// reports of the same owner (see [`cleanup`]).
///
/// Only a report that is not saved is an error: without a summary the scan is not
/// offered on the start screen, and an old report left over is removed next time.
pub(crate) fn save(dir: &Path, report: &ScanReport) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = write(dir, report)?;
    cleanup::remove_old(dir, report);
    Ok(path)
}

/// Writes a report that the user has changed, and its summary, over the saved ones
/// (SPEC-11 §4.1), each atomically. Unlike a new scan it removes no old reports. If all of
/// `dir` is gone (an unplugged drive), that is an error.
pub fn save_changed_scan(dir: &Path, report: &ScanReport) -> io::Result<()> {
    write(dir, report).map(drop)
}

/// The report and its summary; only a failure of the report is an error.
fn write(dir: &Path, report: &ScanReport) -> io::Result<PathBuf> {
    let path = file(dir, report.scan_id, REPORT);
    write_json(&path, report)?;
    let summary = file(dir, report.scan_id, SUMMARY);
    if let Err(error) = write_json(&summary, &ScanSummary::of(report)) {
        tracing::warn!(%error, "the summary of the scan is not saved");
    }
    Ok(path)
}

/// Writes `<path>.tmp` and renames it to `path`. If that fails, `path` is as it was and
/// the temporary file is removed.
fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let json = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    // A link would be written through.
    if std::fs::symlink_metadata(&tmp).is_ok_and(|m| !m.is_file()) {
        return Err(io::Error::other(
            "the name of the temporary file is taken by a folder or a link",
        ));
    }
    // A file that cannot be created or opened is not ours to remove.
    let mut file = File::create(&tmp)?;
    let written = file.write_all(&json);
    drop(file);
    let result = written.and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() && is_regular_file(&tmp) {
        if let Err(error) = std::fs::remove_file(&tmp) {
            tracing::warn!(%error, "a temporary file of a scan is not removed");
        }
    }
    result
}

/// `<dir>/<id><suffix>`.
fn file(dir: &Path, id: Uuid, suffix: &str) -> PathBuf {
    dir.join(format!("{id}{suffix}"))
}

/// Ids of the regular files in `dir` named exactly `<id><suffix>`, with the id as
/// [`save`] writes it. An unreadable folder has none.
fn scan_ids(dir: &Path, suffix: &str) -> Vec<Uuid> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        // The type of the entry itself: a link is not a file here.
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|entry| scan_id(entry.file_name().to_str()?, suffix))
        .collect()
}

/// The id in `<id><suffix>`. Other spellings of a UUID (braces, no hyphens, capitals)
/// are not names of ours.
fn scan_id(name: &str, suffix: &str) -> Option<Uuid> {
    let stem = name.strip_suffix(suffix)?;
    let id = Uuid::try_parse(stem).ok()?;
    (id.to_string() == stem).then_some(id)
}

/// A file itself, not a folder and not a link to a file.
fn is_regular_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

fn read_summary(dir: &Path, id: Uuid) -> Option<ScanSummary> {
    let mut json = Vec::new();
    File::open(file(dir, id, SUMMARY))
        .ok()?
        .take(MAX_SUMMARY_BYTES)
        .read_to_end(&mut json)
        .ok()?;
    let summary: ScanSummary = serde_json::from_slice(&json).ok()?;
    (summary.scan_id == id).then_some(summary)
}
