//! `verify_hashes`: reads the selected files of the backup (SPEC-13 FR-13-03).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use sk_core::model::FindingId;
use sk_core::path::to_extended;

use super::hash::{parse, Hasher};
use super::EntryProblem;
use crate::{OpenedBackup, RestoreError};

/// What is damaged in the backup.
#[derive(Default)]
pub(super) struct Damage {
    /// By index in `manifest.entries`.
    pub entries: BTreeMap<usize, EntryProblem>,
    /// Findings with damaged files, registry keys or exports.
    pub findings: BTreeSet<FindingId>,
}

/// Checks all files of the `selected` findings. A damaged one does not stop the check; a
/// backup that is gone does.
pub(super) fn verify(
    backup: &OpenedBackup,
    selected: &BTreeSet<&FindingId>,
    hasher: &mut Hasher<'_>,
) -> Result<Damage, RestoreError> {
    let manifest = &backup.manifest;
    let mut damage = Damage::default();
    // The order of writing: an archive is read from its start to its end.
    let exports = manifest.exports.iter();
    let exports = exports.filter(|export| selected.contains(&export.finding_id));
    for export in exports {
        for file in &export.files {
            let hash = Some(file.blake3.as_str());
            if check(backup, &file.archive_path, file.size, hash, hasher)?.is_some() {
                damage.findings.insert(export.finding_id.clone());
            }
        }
    }
    let findings = manifest.findings.iter();
    for finding in findings.filter(|finding| selected.contains(&finding.id)) {
        let Some(path) = &finding.archive_path else {
            continue;
        };
        let size = finding.size.unwrap_or_default();
        if check(backup, path, size, finding.blake3.as_deref(), hasher)?.is_some() {
            damage.findings.insert(finding.id.clone());
        }
    }
    let entries = manifest.entries.iter().enumerate();
    let files = entries.filter(|(_, entry)| {
        entry.kind == sk_backup::EntryKind::File && selected.contains(&entry.finding_id)
    });
    for (index, entry) in files {
        let hash = entry.blake3.as_deref();
        if let Some(problem) = check(backup, &entry.archive_path, entry.size, hash, hasher)? {
            damage.entries.insert(index, problem);
            damage.findings.insert(entry.finding_id.clone());
        }
    }
    Ok(damage)
}

fn check(
    backup: &OpenedBackup,
    archive_path: &str,
    size: u64,
    expected: Option<&str>,
    hasher: &mut Hasher<'_>,
) -> Result<Option<EntryProblem>, RestoreError> {
    hasher.check_cancel()?;
    let problem = match backup.read_file(archive_path, |content| hasher.hash(content, size)) {
        Ok(hash) => match (hash?, parse(expected)) {
            (Ok(Some(hash)), Some(expected)) if hash == expected => return Ok(None),
            _ => EntryProblem::Corrupted,
        },
        Err(RestoreError::MissingInArchive { .. }) => EntryProblem::MissingInArchive,
        Err(_) => EntryProblem::Corrupted,
    };
    // Without the drive every file would look damaged.
    match fs::metadata(to_extended(backup.path())) {
        Ok(_) => Ok(Some(problem)),
        Err(source) => Err(RestoreError::Io {
            path: backup.path().to_path_buf(),
            source,
        }),
    }
}
