//! What `backup` tells the user.

use std::fmt::Display;
use std::path::Path;

use indicatif::HumanBytes;
use sk_backup::{
    BackupError, BackupEstimate, BackupManifest, BackupResult, BackupTarget, EstimateBlocker,
    EstimateWarning, FsLimitSubject, LockedEntry,
};
use sk_core::model::{FindingId, ScanReport};

/// Items of a list that are printed; the report in the backup has all of them.
const SHOWN: usize = 20;

pub(super) const PLAIN_COPY_WARNING: &str = "\
warning: while the backup is written, an unencrypted copy of it is in the target folder. It is \
removed after the encryption, but could be restored with special programs: do not use a drive \
that others can get";

/// The answer to the first Ctrl+C; `finishing` after the start of `BackupPhase::Finish`.
pub(super) fn interrupted(finishing: bool) -> &'static str {
    if finishing {
        "too late to cancel, the backup is almost finished; press Ctrl+C again to stop at once"
    } else {
        "cancelling; press Ctrl+C again to stop at once"
    }
}

/// `a, b, c and 4 more`.
pub(super) fn list(items: &[impl Display]) -> String {
    let shown: Vec<String> = items.iter().take(SHOWN).map(ToString::to_string).collect();
    let mut text = shown.join(", ");
    if items.len() > SHOWN {
        text.push_str(&format!(" and {} more", items.len() - SHOWN));
    }
    text
}

/// `"title" (id)`.
fn name(id: &FindingId, report: &ScanReport) -> String {
    match report.findings.iter().find(|f| f.id == *id) {
        Some(finding) => format!("\"{}\" ({})", finding.title, id.as_str()),
        None => id.as_str().to_owned(),
    }
}

fn names(ids: &[FindingId], report: &ScanReport) -> String {
    list(&ids.iter().map(|id| name(id, report)).collect::<Vec<_>>())
}

/// One line before the backup.
pub(super) fn plan(estimate: &BackupEstimate, findings: usize, target: &BackupTarget) -> String {
    format!(
        "{findings} findings, {} files, {}; the backup needs about {} of {} free in {}",
        estimate.file_count,
        HumanBytes(estimate.total_bytes),
        HumanBytes(estimate.estimated_archive_bytes),
        HumanBytes(estimate.free_bytes),
        target.parent_dir.display()
    )
}

pub(super) fn warning(warning: &EstimateWarning, report: &ScanReport) -> String {
    match warning {
        EstimateWarning::Sensitive { count } => format!(
            "{count} selected findings may hold passwords, keys or personal data; --encrypt \
             protects the backup with a passphrase"
        ),
        EstimateWarning::RequiresElevation { ids } => format!(
            "Windows will ask for administrator rights for {}; if you decline, the rest is \
             saved without them",
            names(ids, report)
        ),
        EstimateWarning::LargeSelection => {
            "the selection is large, the backup can take hours".to_owned()
        }
        EstimateWarning::TargetOnSystemDrive => {
            "the target is on the system drive: copy the backup to another drive before Windows \
             is reinstalled, or it will be lost"
                .to_owned()
        }
        EstimateWarning::TargetOnSystemDisk => {
            "the target is on the same disk as Windows: the backup survives only if you do not \
             delete all partitions of the disk when Windows is installed"
                .to_owned()
        }
        EstimateWarning::StalePartial { path, .. } if is_encrypted(path) => format!(
            "an interrupted backup left {}. It is encrypted but not finished; delete it if you \
             do not need it",
            path.display()
        ),
        EstimateWarning::StalePartial { path, .. } => format!(
            "an interrupted backup left {}. It is not encrypted and may hold private data; \
             delete it if you do not need it",
            path.display()
        ),
        EstimateWarning::HugeFile { finding, bytes } => format!(
            "{} has a file of {}",
            name(finding, report),
            HumanBytes(*bytes)
        ),
        EstimateWarning::UnknownSize { ids } => format!(
            "the size of {} is not known, the backup may need more space",
            names(ids, report)
        ),
        EstimateWarning::ExclusionsChanged => {
            "the exclusions have changed since the scan: some of the selected files may be left \
             out of the backup; scan again to see what will be saved"
                .to_owned()
        }
    }
}

/// `<name>.zip.age.partial` (SPEC-10 §4.7).
fn is_encrypted(partial: &Path) -> bool {
    let name = partial.to_string_lossy().to_lowercase();
    name.ends_with(".age.partial")
}

/// What a backup that ended without a result may have left in the target folder.
pub(super) fn unfinished(path: &Path) -> String {
    let encrypted = if is_encrypted(path) {
        ""
    } else {
        ", NOT encrypted"
    };
    format!(
        "an unfinished backup{encrypted} is left: {}; delete it if you do not need it",
        path.display()
    )
}

/// Where to look after a backup that was not ended properly. Its temporary folder is in the
/// data folder if the target is a network drive or has a long path.
pub(super) fn may_remain(target: &Path, data_dir: &Path) -> String {
    format!(
        "an unfinished backup, a file or folder `*.partial`, may remain in {}, and temporary \
         files, a folder `backup.tmp*.partial`, may remain in {}. They may hold private data \
         that is not encrypted, e.g. Wi-Fi keys",
        target.display(),
        data_dir.display()
    )
}

/// Why the backup cannot start, and what helps.
pub(super) fn blocked(
    blockers: &[EstimateBlocker],
    report: &ScanReport,
    target: &BackupTarget,
) -> String {
    let mut text = "the backup cannot start".to_owned();
    for blocker in blockers {
        text.push_str("\n  - ");
        text.push_str(&self::blocker(blocker, report, target));
    }
    text
}

fn blocker(blocker: &EstimateBlocker, report: &ScanReport, target: &BackupTarget) -> String {
    let folder = target.parent_dir.display();
    match blocker {
        EstimateBlocker::InsufficientSpace { required_bytes } => format!(
            "not enough space: the backup needs {} free in {folder}; free some space, choose \
             another drive or select less",
            HumanBytes(*required_bytes)
        ),
        EstimateBlocker::FsLimit {
            subject,
            bytes,
            max_bytes,
        } => {
            let (what, help) = match subject {
                FsLimitSubject::File => ("a selected file of", ""),
                FsLimitSubject::Archive => (
                    "the archive of about",
                    ", or use --format dir, which writes no single large file",
                ),
            };
            format!(
                "{what} {} is too large: the file system of {folder} (FAT32) allows files up \
                 to {}; use a drive with exFAT or NTFS{help}",
                HumanBytes(*bytes),
                HumanBytes(*max_bytes)
            )
        }
        EstimateBlocker::TargetInsideSource { finding } => format!(
            "{folder} is inside the selected folder of {}; choose a folder outside of it",
            name(finding, report)
        ),
        EstimateBlocker::EncryptWithDir => {
            "only a zip can be encrypted: use --format zip, or no encryption (--encrypt, \
             `backup.encrypt` in the config)"
                .to_owned()
        }
        EstimateBlocker::NotWritable if !target.parent_dir.is_dir() => {
            format!("{folder} is not an existing folder; create it first")
        }
        EstimateBlocker::NotWritable => {
            format!("{folder} cannot be written; check its permissions or choose another folder")
        }
    }
}

/// The message of a failed backup; [`left_behind`] is printed separately.
pub(super) fn failure(
    error: &BackupError,
    report: &ScanReport,
    target: &BackupTarget,
) -> anyhow::Error {
    match error {
        BackupError::Blocked { blockers } => anyhow::anyhow!(blocked(blockers, report, target)),
        BackupError::Cleanup {
            cause: Some(cause), ..
        } => failure(cause, report, target),
        // Its text has the source already.
        error => anyhow::anyhow!("{error}"),
    }
}

/// The files that an unfinished backup has left on the disk.
pub(super) fn left_behind(error: &BackupError) -> Vec<String> {
    let kept = |path: &Path| {
        format!(
            "the unfinished backup is kept, not encrypted: {}",
            path.display()
        )
    };
    match error {
        BackupError::Cancelled { partial }
        | BackupError::DiskFull { partial, .. }
        | BackupError::TargetLost { partial, .. } => partial.iter().map(|p| kept(p)).collect(),
        BackupError::EntryLog { partial } | BackupError::Unverified { partial, .. } => {
            vec![kept(partial)]
        }
        BackupError::NotEncrypted { partial, .. } => vec![format!(
            "the only copy of the backup is NOT ENCRYPTED: {}; remove `.partial` from its name \
             to use it",
            partial.display()
        )],
        BackupError::Rename {
            partial,
            unencrypted_copy: plain,
            ..
        } => {
            let mut lines = vec![format!(
                "the backup is written: remove `.partial` from the name of {} to finish it",
                partial.display()
            )];
            lines.extend(plain.iter().map(|p| unencrypted_copy(p)));
            lines
        }
        BackupError::Cleanup { paths, cause, .. } => {
            let mut lines: Vec<String> = paths
                .iter()
                .map(|path| {
                    format!(
                        "could not remove {}; it may hold private data, delete it yourself",
                        path.display()
                    )
                })
                .collect();
            if let Some(cause) = cause {
                lines.extend(left_behind(cause));
            }
            lines
        }
        _ => Vec::new(),
    }
}

pub(super) fn unencrypted_copy(path: &Path) -> String {
    format!(
        "an UNENCRYPTED copy of the backup is left: {}; delete it if you do not need it",
        path.display()
    )
}

/// The result of a backup that is written.
pub(super) fn summary(result: &BackupResult) -> Vec<String> {
    let manifest = &result.manifest;
    let totals = &manifest.totals;
    let mut lines = vec![format!(
        "{} files, {} saved ({} on the disk), {} locked, {} errors{}",
        totals.files,
        HumanBytes(totals.bytes),
        HumanBytes(totals.archive_bytes),
        totals.locked,
        totals.errors,
        if manifest.verification.performed {
            ""
        } else {
            ", not verified"
        }
    )];
    lines.extend(not_saved(manifest));
    lines
}

/// What is missing in a backup that is written, but has failed after that.
pub(super) fn not_saved_after(error: &BackupError) -> Vec<String> {
    match error {
        BackupError::NotEncrypted { manifest, .. } | BackupError::Rename { manifest, .. } => {
            not_saved(manifest)
        }
        BackupError::Cleanup {
            cause: Some(cause), ..
        } => not_saved_after(cause),
        _ => Vec::new(),
    }
}

/// The locked files and the errors of a backup.
fn not_saved(manifest: &BackupManifest) -> Vec<String> {
    let mut lines = Vec::new();
    if !manifest.locked.is_empty() {
        lines.push(
            "not saved, because other programs use these files (close them and back up again):"
                .to_owned(),
        );
        lines.extend(manifest.locked.iter().take(SHOWN).map(locked));
        lines.extend(more(manifest.locked.len()));
    }
    if !manifest.errors.is_empty() {
        lines.push("errors:".to_owned());
        for error in manifest.errors.iter().take(SHOWN) {
            let code = serde_json::to_value(error.code).unwrap_or_default();
            let code = code.as_str().unwrap_or("error");
            let source = error.source.as_ref().map(|s| s.as_str());
            let finding = error.finding_id.as_ref().map(|id| {
                let finding = manifest.findings.iter().find(|f| f.id == *id);
                finding.map_or(id.as_str(), |f| f.title.as_str())
            });
            let what = source.or(finding).unwrap_or("backup");
            lines.push(format!("  {what}: {code}: {}", error.message));
        }
        lines.extend(more(manifest.errors.len()));
    }
    lines
}

/// `  {APPDATA}\x (Chrome, chrome.exe 123)`.
fn locked(entry: &LockedEntry) -> String {
    let processes: Vec<String> = entry
        .processes
        .iter()
        .map(|p| format!("{}, {} {}", p.app_name, p.name, p.pid))
        .collect();
    if processes.is_empty() {
        return format!("  {}", entry.source.as_str());
    }
    format!("  {} ({})", entry.source.as_str(), processes.join("; "))
}

fn more(count: usize) -> Option<String> {
    let hidden = count.checked_sub(SHOWN).filter(|hidden| *hidden > 0)?;
    Some(format!(
        "  and {hidden} more, see report.html in the backup"
    ))
}
