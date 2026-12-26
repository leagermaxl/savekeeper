//! Protection against paths that lead out of the backup (zip-slip, SPEC-13 §5).

use sk_backup::{is_valid_archive_path, BackupManifest, EntryKind};

use crate::RestoreError;

/// Refuses the backup if a path in its manifest is not where the backup writer puts it
/// (SPEC-10 §4.2). Restore builds target paths from what follows `files/<id>/` and from
/// `original_name` (SPEC-13 §4.2), and file names from the identifiers.
pub(crate) fn check_manifest(manifest: &BackupManifest) -> Result<(), RestoreError> {
    for finding in &manifest.findings {
        let id = finding.id.as_str();
        check_id(id)?;
        if let Some(dir) = &finding.archive_dir {
            ensure(dir.strip_prefix("files/") == Some(id), dir)?;
        }
        if let Some(path) = &finding.archive_path {
            let name = path.strip_prefix("registry/");
            let name = name.and_then(|name| name.strip_suffix(".reg"));
            ensure(name == Some(id), path)?;
        }
    }
    for entry in &manifest.entries {
        let id = entry.finding_id.as_str();
        check_id(id)?;
        let path = &entry.archive_path;
        let inside = path.strip_prefix("files/");
        let inside = inside.and_then(|path| path.strip_prefix(id));
        let in_place = inside.is_some_and(|rest| {
            // The root folder of a finding may itself be a link.
            rest.starts_with('/') || (rest.is_empty() && entry.kind == EntryKind::Symlink)
        });
        check_path(path, in_place)?;
        check_original(entry.original_name.as_deref())?;
    }
    for export in &manifest.exports {
        check_id(export.finding_id.as_str())?;
        for file in &export.files {
            check_path(&file.archive_path, file.archive_path.starts_with("system/"))?;
            check_original(file.original_name.as_deref())?;
        }
    }
    Ok(())
}

/// Refuses an archive with an unsafe name, even if the manifest does not have it.
pub(crate) fn check_zip_name(raw: &[u8]) -> Result<(), RestoreError> {
    let name = std::str::from_utf8(raw).ok();
    // A folder ends with `/`.
    let path = name.map(|name| name.strip_suffix('/').unwrap_or(name));
    if path.is_some_and(is_valid_archive_path) {
        return Ok(());
    }
    Err(untrusted(&String::from_utf8_lossy(raw)))
}

/// Refuses a path that cannot be in a backup.
pub(crate) fn check_archive_path(path: &str) -> Result<(), RestoreError> {
    check_path(path, true)
}

fn check_path(path: &str, in_place: bool) -> Result<(), RestoreError> {
    ensure(in_place && is_valid_archive_path(path), path)
}

/// An identifier is one file name.
fn check_id(id: &str) -> Result<(), RestoreError> {
    ensure(!id.contains('/') && is_valid_archive_path(id), id)
}

/// The name before it was escaped may be one that a backup cannot have, such as `CON`, but
/// it stays below the folder of the finding too.
///
/// Names of dots and spaces only, such as `...` or `.. `, exist in NTFS and pass, but
/// Windows may shorten them to `..`: a target path must take the escaped name from
/// `archive_path` for them (SPEC-13 §4.1).
fn check_original(name: Option<&str>) -> Result<(), RestoreError> {
    let Some(name) = name else {
        return Ok(());
    };
    let is_unsafe =
        |part: &str| matches!(part, "" | "." | "..") || part.contains(['\\', ':', '\0']);
    ensure(!name.split('/').any(is_unsafe), name)
}

fn ensure(safe: bool, path: &str) -> Result<(), RestoreError> {
    if safe {
        Ok(())
    } else {
        Err(untrusted(path))
    }
}

fn untrusted(path: &str) -> RestoreError {
    RestoreError::Untrusted {
        archive_path: path.to_owned(),
    }
}
