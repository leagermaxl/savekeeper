//! Registry keys of the backup (SPEC-13 FR-13-09, §4.4).

use std::fs;
use std::io::Read;

use sk_backup::{ManifestFinding, ManifestTarget};
use sk_core::model::RegHive;
use sk_core::path::to_extended;
use sk_core::registry::{KeyState, RegistryReader};
use sk_core::CancellationToken;

use super::hash::parse;
use super::types::PlannedRegistry;
use super::{BlockReason, EntryProblem, PlanStatus};
use crate::reg_file::{check_key, starts_programs, RegFile, Scope, Unusable};
use crate::{OpenedBackup, RestoreError};

/// Largest `.reg` file that is read; real ones are some KiB.
const MAX_BYTES: u64 = 64 << 20;

/// Why a key is not restored.
#[derive(Debug)]
pub(crate) struct KeyProblem {
    pub problem: EntryProblem,
    pub message: String,
}

/// The key that a registry finding is about, relative to `HKEY_CURRENT_USER`, and whether its
/// subkeys belong to it. `None` for other findings.
pub(crate) fn key_of(finding: &ManifestFinding) -> Option<Result<(String, bool), BlockReason>> {
    match &finding.target {
        ManifestTarget::Registry {
            hive: RegHive::Hkcu,
            key,
            recursive,
        } => Some(check_key(key).map(|key| (key, *recursive))),
        ManifestTarget::Registry {
            hive: RegHive::Hklm,
            ..
        } => Some(Err(BlockReason::ForeignHive)),
        _ => None,
    }
}

/// Reads the saved values of `scope` from the file `archive_path` of `finding`, checks its hash
/// and everything in it. The outer error is a backup that is gone.
pub(crate) fn load(
    backup: &OpenedBackup,
    finding: &ManifestFinding,
    archive_path: &str,
    scope: Scope<'_>,
) -> Result<Result<RegFile, KeyProblem>, RestoreError> {
    let corrupted = |message: &str| KeyProblem {
        problem: EntryProblem::Corrupted,
        message: message.to_owned(),
    };
    let size = finding.size.unwrap_or_default();
    if size > MAX_BYTES {
        return Ok(Err(corrupted("the registry file is too large")));
    }
    let read = |content: &mut dyn Read| {
        let mut bytes = Vec::new();
        content
            .take(size + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    };
    let bytes = match backup.read_file(archive_path, read) {
        Ok(Ok(bytes)) => bytes,
        failed => {
            check_backup(backup)?;
            return Ok(Err(match failed {
                Err(RestoreError::MissingInArchive { .. }) => KeyProblem {
                    problem: EntryProblem::MissingInArchive,
                    message: String::new(),
                },
                Err(e) => corrupted(&e.to_string()),
                Ok(Err(e)) => corrupted(&e.to_string()),
                Ok(Ok(_)) => corrupted(""),
            }));
        }
    };
    let hash = parse(finding.blake3.as_deref());
    if bytes.len() as u64 != size || hash != Some(blake3::hash(&bytes)) {
        return Ok(Err(corrupted("the registry file has another hash")));
    }
    Ok(match RegFile::parse(&bytes, scope) {
        Ok(file) if file.has_links() => Err(corrupted("the registry file makes a link")),
        Ok(file) => Ok(file),
        Err(Unusable::Blocked(reason)) => Err(KeyProblem {
            problem: EntryProblem::Blocked(reason),
            message: String::new(),
        }),
        Err(Unusable::Invalid(reason)) => Err(corrupted(&format!("the registry file: {reason}"))),
    })
}

/// Without its drive everything in a backup would look damaged.
pub(super) fn check_backup(backup: &OpenedBackup) -> Result<(), RestoreError> {
    match fs::metadata(to_extended(backup.path())) {
        Ok(_) => Ok(()),
        Err(source) => Err(RestoreError::Io {
            path: backup.path().to_path_buf(),
            source,
        }),
    }
}

/// What a plan says about a registry finding.
pub(super) struct Checked {
    pub planned: PlannedRegistry,
    /// Another status than the one of its place.
    pub status: Option<PlanStatus>,
    pub starts_programs: bool,
}

/// Looks into the file of a finding whose place is good. `None` if it is no registry key, or the
/// backup could not save it.
pub(super) fn check(
    backup: &OpenedBackup,
    finding: &ManifestFinding,
    registry: &dyn RegistryReader,
    cancel: &CancellationToken,
) -> Result<Option<Checked>, RestoreError> {
    let (Some(Ok((key, recursive))), Some(archive_path)) = (key_of(finding), &finding.archive_path)
    else {
        return Ok(None);
    };
    if cancel.is_cancelled() {
        return Err(RestoreError::Cancelled);
    }
    let scope = Scope {
        key: &key,
        recursive,
    };
    let (status, starts) = match load(backup, finding, archive_path, scope)? {
        Ok(file) => (None, file.paths().any(starts_programs)),
        Err(problem) => {
            let status = match problem.problem {
                EntryProblem::Blocked(reason) => PlanStatus::Blocked { reason },
                EntryProblem::Corrupted | EntryProblem::MissingInArchive => PlanStatus::Corrupted,
            };
            (Some(status), false)
        }
    };
    Ok(Some(Checked {
        planned: PlannedRegistry {
            exists: registry.key_state(RegHive::Hkcu, &key) != KeyState::Missing,
            key: format!(r"HKCU\{key}"),
        },
        status,
        starts_programs: starts,
    }))
}
