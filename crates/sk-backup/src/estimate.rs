//! Preliminary check of a backup: size, free space, file system limits (FR-10-03, §4.6).
//!
//! [`estimate`] inspects the target folder once ([`TargetProbe`]) and then applies the
//! rules of §4.6 in [`evaluate`], which is pure and tested without a real disk.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use sk_core::config::BackupFormat;
use sk_core::fs::{volume_info, VolumeInfo};
use sk_core::model::{Category, Finding, FindingId, ScanReport, Sensitivity, Target};
use sk_core::path::{starts_with_ci, to_extended};

use crate::error::BackupError;
use crate::stale::{stale_partials, StalePartial};
use crate::types::{
    BackupEstimate, BackupOptions, BackupRequest, BackupTarget, EstimateBlocker, EstimateWarning,
    FsKind, FsLimitSubject, SizeEstimate,
};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
/// Space reserved on top of the backup itself (§4.6).
const SPACE_RESERVE: u64 = 50 * MIB;
/// Largest file FAT32 accepts: 4 GiB − 1 (FR-10-04).
pub(crate) const FAT32_MAX_FILE: u64 = 4 * GIB - 1;
/// A file above this size needs explicit confirmation (§5).
pub(crate) const HUGE_FILE_BYTES: u64 = 50 * GIB;
/// A selection of at least this size gets [`EstimateWarning::LargeSelection`].
pub(crate) const LARGE_SELECTION_BYTES: u64 = 100 * GIB;
/// Assumed size of a registry or system export without stats (FR-10-13: unknown until run).
pub(crate) const EXPORT_ESTIMATE_BYTES: u64 = MIB;

/// Preliminary check of a backup before it starts (FR-10-03, §4.6).
///
/// Reads the target folder (volume, write access, stale `.partial`) and the stats of the
/// selected findings; selected ids that are not in the report are ignored. A missing
/// target folder is the blocker [`EstimateBlocker::NotWritable`]; a folder whose volume
/// cannot be queried is [`BackupError::Target`].
pub fn estimate(req: &BackupRequest) -> Result<BackupEstimate, BackupError> {
    let probe = TargetProbe::inspect(&req.target)?;
    Ok(evaluate(req, &probe))
}

/// Size of a backup of `selection` before a target is chosen (§4.6). [`estimate`] has the same
/// numbers, because it calls this.
///
/// `required_bytes` is the free space the backup needs. A `dir` backup cannot be encrypted, so
/// `encrypt` does not change its numbers.
pub fn estimate_size(
    report: &ScanReport,
    selection: &BTreeSet<FindingId>,
    format: BackupFormat,
    compression_level: u8,
    encrypt: bool,
) -> SizeEstimate {
    let (mut total_bytes, mut file_count, mut archive_bytes) = (0u64, 0u64, 0u64);
    for finding in without_nested(&selected_findings(report, selection)) {
        let Some(size) = size_of(finding) else {
            continue;
        };
        total_bytes = total_bytes.saturating_add(size.bytes);
        file_count = file_count.saturating_add(size.files);
        let ratio = compression_permille(finding.category, compression_level);
        archive_bytes = archive_bytes.saturating_add(scale(size.bytes, ratio, 1000));
    }
    let zip = format == BackupFormat::Zip;
    SizeEstimate {
        total_bytes,
        file_count,
        estimated_archive_bytes: archive_bytes,
        required_bytes: required_bytes(archive_bytes, total_bytes, zip, encrypt),
    }
}

/// The selected findings that [`estimate_size`] counts, in report order, with the bytes each
/// adds: 0 if the size is unknown.
pub fn counted_findings<'a>(
    report: &'a ScanReport,
    selection: &BTreeSet<FindingId>,
) -> Vec<(&'a Finding, u64)> {
    without_nested(&selected_findings(report, selection))
        .into_iter()
        .map(|finding| (finding, size_of(finding).map_or(0, |size| size.bytes)))
        .collect()
}

/// What [`estimate`] learns about the target folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TargetProbe {
    /// Volume of the folder; `None` if the folder does not exist.
    pub volume: Option<VolumeInfo>,
    /// A file can be created in the folder.
    pub writable: bool,
    /// `.partial` backups left in the folder (§5).
    pub stale_partials: Vec<StalePartial>,
}

impl TargetProbe {
    fn inspect(target: &BackupTarget) -> Result<Self, BackupError> {
        let dir = &target.parent_dir;
        let volume = match volume_info(dir) {
            Ok(volume) => Some(volume),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => None,
            Err(source) => {
                return Err(BackupError::Target {
                    path: dir.clone(),
                    source,
                })
            }
        };
        let writable = volume.is_some() && can_create_file(dir);
        let stale_partials = if volume.is_some() {
            stale_partials(dir)
        } else {
            Vec::new()
        };
        Ok(Self {
            volume,
            writable,
            stale_partials,
        })
    }
}

/// Creates and removes an empty probe file in `dir`.
fn can_create_file(dir: &Path) -> bool {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let probe = to_extended(&dir.join(format!(
        ".savekeeper-write-test-{}-{n}.tmp",
        std::process::id()
    )));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            // Only our own empty probe file; a leftover is harmless.
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Applies the rules of §4.6 to the request and the inspected target.
pub(crate) fn evaluate(req: &BackupRequest, probe: &TargetProbe) -> BackupEstimate {
    let selected = selected_findings(&req.report, &req.selection);
    let counted = without_nested(&selected);
    let encrypted = req.options.encryption.is_some();
    let zip = req.options.format == BackupFormat::Zip;
    let size = estimate_size(
        &req.report,
        &req.selection,
        req.options.format,
        req.options.compression_level,
        encrypted,
    );
    let details = Details::of(&counted);

    let mut blockers = Vec::new();
    if !zip && encrypted {
        blockers.push(EstimateBlocker::EncryptWithDir);
    }
    if !probe.writable {
        blockers.push(EstimateBlocker::NotWritable);
    }
    let parent = std::path::absolute(&req.target.parent_dir)
        .unwrap_or_else(|_| req.target.parent_dir.clone());
    for finding in &counted {
        if let Target::FileSet { resolved, .. } = &finding.target {
            if starts_with_ci(&parent, resolved) {
                blockers.push(EstimateBlocker::TargetInsideSource {
                    finding: finding.id.clone(),
                });
            }
        }
    }

    let fs_kind = probe.volume.as_ref().map_or_else(unknown_fs, fs_kind);
    let free_bytes = probe.volume.as_ref().map_or(0, |v| v.free_bytes);
    if probe.volume.is_some() {
        if free_bytes < size.required_bytes {
            blockers.push(EstimateBlocker::InsufficientSpace {
                required_bytes: size.required_bytes,
            });
        }
        if fs_kind == FsKind::Fat32 {
            if let Some(largest) = details.largest_file.filter(|&b| b > FAT32_MAX_FILE) {
                blockers.push(EstimateBlocker::FsLimit {
                    subject: FsLimitSubject::File,
                    bytes: largest,
                    max_bytes: FAT32_MAX_FILE,
                });
            }
            if zip && size.estimated_archive_bytes > FAT32_MAX_FILE {
                blockers.push(EstimateBlocker::FsLimit {
                    subject: FsLimitSubject::Archive,
                    bytes: size.estimated_archive_bytes,
                    max_bytes: FAT32_MAX_FILE,
                });
            }
        }
    }

    let mut warnings = Vec::new();
    if probe.volume.as_ref().is_some_and(|v| v.system) {
        warnings.push(EstimateWarning::TargetOnSystemDrive);
    }
    if probe
        .volume
        .as_ref()
        .is_some_and(|v| v.system_disk && !v.system)
    {
        warnings.push(EstimateWarning::TargetOnSystemDisk);
    }
    warnings.extend(probe.stale_partials.iter().cloned().map(Into::into));
    let sensitive = selected
        .iter()
        .filter(|f| f.sensitivity == Sensitivity::High || f.category == Category::Credentials)
        .count();
    if sensitive > 0 && !encrypted {
        warnings.push(EstimateWarning::Sensitive {
            count: u32::try_from(sensitive).unwrap_or(u32::MAX),
        });
    }
    if !req.report.environment.is_elevated {
        let ids: Vec<FindingId> = selected
            .iter()
            .filter(|f| f.requires_elevation)
            .map(|f| f.id.clone())
            .collect();
        if !ids.is_empty() {
            warnings.push(EstimateWarning::RequiresElevation { ids });
        }
    }
    if !details.unknown.is_empty() {
        warnings.push(EstimateWarning::UnknownSize {
            ids: details.unknown,
        });
    }
    warnings.extend(
        details
            .huge
            .into_iter()
            .map(|(finding, bytes)| EstimateWarning::HugeFile { finding, bytes }),
    );
    if size.total_bytes >= LARGE_SELECTION_BYTES {
        warnings.push(EstimateWarning::LargeSelection);
    }

    BackupEstimate {
        total_bytes: size.total_bytes,
        file_count: size.file_count,
        estimated_archive_bytes: size.estimated_archive_bytes,
        free_bytes,
        fs_kind,
        largest_file_bytes: details.largest_file,
        blockers,
        warnings,
    }
}

/// Selected findings in report order.
fn selected_findings<'a>(
    report: &'a ScanReport,
    selection: &BTreeSet<FindingId>,
) -> Vec<&'a Finding> {
    report
        .findings
        .iter()
        .filter(|f| selection.contains(&f.id))
        .collect()
}

/// Drops nested findings (tag `nested`, SPEC-09 FR-09-02) whose parent is also selected:
/// the parent's stats already include their files. Alternatives stay.
pub(crate) fn without_nested<'a>(selected: &[&'a Finding]) -> Vec<&'a Finding> {
    let ids: BTreeSet<&FindingId> = selected.iter().map(|f| &f.id).collect();
    let covered: BTreeSet<&FindingId> = selected
        .iter()
        .flat_map(|f| f.children.iter())
        .filter(|child| ids.contains(child))
        .collect();
    selected
        .iter()
        .filter(|f| !(covered.contains(&f.id) && f.tags.iter().any(|t| t == "nested")))
        .copied()
        .collect()
}

/// Size of one finding.
struct FindingSize {
    bytes: u64,
    files: u64,
    largest_file: Option<u64>,
}

/// Size of `finding` as far as the scan knows it; `None` is [`EstimateWarning::UnknownSize`].
fn size_of(finding: &Finding) -> Option<FindingSize> {
    match (&finding.stats, &finding.target) {
        (Some(stats), target) => Some(FindingSize {
            bytes: stats.total_bytes,
            files: stats.file_count,
            largest_file: stats
                .largest_file_bytes
                .or_else(|| matches!(target, Target::File { .. }).then_some(stats.total_bytes)),
        }),
        (None, Target::Registry { .. } | Target::SystemExport { .. }) => Some(FindingSize {
            bytes: EXPORT_ESTIMATE_BYTES,
            files: 1,
            largest_file: None,
        }),
        (None, Target::FileSet { .. } | Target::File { .. }) => None,
    }
}

/// What the checks need to know about the counted findings besides their [`SizeEstimate`].
#[derive(Debug, Default)]
struct Details {
    largest_file: Option<u64>,
    unknown: Vec<FindingId>,
    huge: Vec<(FindingId, u64)>,
}

impl Details {
    fn of(findings: &[&Finding]) -> Self {
        let mut details = Self::default();
        for finding in findings {
            let Some(size) = size_of(finding) else {
                details.unknown.push(finding.id.clone());
                continue;
            };
            details.largest_file = details.largest_file.max(size.largest_file);
            if let Some(largest) = size.largest_file.filter(|&b| b > HUGE_FILE_BYTES) {
                details.huge.push((finding.id.clone(), largest));
            }
        }
        details
    }
}

/// Compression ratio of a category in thousandths (§4.6); level 0 stores, ratio 1.
pub(crate) fn compression_permille(category: Category, compression_level: u8) -> u64 {
    if compression_level == 0 {
        return 1000;
    }
    match category {
        Category::GameSave => 600,
        Category::AppConfig => 300,
        Category::AppData => 700,
        Category::UserFiles => 950,
        Category::DevEnvironment => 500,
        _ => 800,
    }
}

/// Free space a backup with the options `options` needs by its estimate (§4.6).
pub(crate) fn required_space(estimate: &BackupEstimate, options: &BackupOptions) -> u64 {
    required_bytes(
        estimate.estimated_archive_bytes,
        estimate.total_bytes,
        options.format == BackupFormat::Zip,
        options.encryption.is_some(),
    )
}

/// Free space the backup needs (§4.6): zip `archive × 1.1 + 50 MiB`, dir
/// `total × 1.05 + 50 MiB`; with encryption the zip and the `.age` coexist, `× 2`.
fn required_bytes(archive_bytes: u64, total_bytes: u64, zip: bool, encrypted: bool) -> u64 {
    let base = if zip {
        scale(archive_bytes, 11, 10)
    } else {
        scale(total_bytes, 105, 100)
    }
    .saturating_add(SPACE_RESERVE);
    if zip && encrypted {
        base.saturating_mul(2)
    } else {
        base
    }
}

/// `value × num / den`, rounded up, saturating at `u64::MAX`.
fn scale(value: u64, num: u64, den: u64) -> u64 {
    let scaled = (u128::from(value) * u128::from(num)).div_ceil(u128::from(den));
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

fn fs_kind(volume: &VolumeInfo) -> FsKind {
    if volume.remote {
        return FsKind::Network;
    }
    let Some(name) = volume.fs_name.as_deref() else {
        return unknown_fs();
    };
    match name.to_ascii_uppercase().as_str() {
        "NTFS" => FsKind::Ntfs,
        "EXFAT" => FsKind::ExFat,
        "FAT32" => FsKind::Fat32,
        "REFS" => FsKind::ReFs,
        _ => FsKind::Other(name.to_owned()),
    }
}

/// File system that could not be determined.
fn unknown_fs() -> FsKind {
    FsKind::Other(String::new())
}

#[cfg(test)]
#[path = "estimate_tests.rs"]
mod tests;
