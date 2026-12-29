//! Names of a file below the folder of its finding (SPEC-13 §4.1, §4.2).

use sk_backup::ManifestEntry;

/// Names of the path of `entry` below `files/<finding_id>/`, as they were before the backup
/// escaped them. Empty for the folder itself.
pub(super) fn relative(entry: &ManifestEntry) -> Vec<&str> {
    unescaped(&entry.archive_path, entry.original_name.as_deref())
}

/// Names of `archive_path` below its second folder, `files/<finding_id>/` or
/// `system/<exporter_id>/`, as they were in `original`, the same path before it was escaped.
pub(crate) fn unescaped<'a>(archive_path: &'a str, original: Option<&'a str>) -> Vec<&'a str> {
    let path = archive_path.splitn(3, '/').nth(2);
    let escaped: Vec<&str> = path
        .map(|path| path.split('/').collect())
        .unwrap_or_default();
    let Some(original) = original else {
        return escaped;
    };
    let original: Vec<&str> = original.split('/').collect();
    if original.len() != escaped.len() {
        return escaped;
    }
    original
        .into_iter()
        .zip(escaped)
        .map(|(original, escaped)| {
            if is_usable(original) {
                original
            } else {
                escaped
            }
        })
        .collect()
}

/// Whether NTFS can have this name. `CON` and `a.` are possible with a `\\?\` path.
fn is_usable(name: &str) -> bool {
    let forbidden = |c: char| {
        matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || u32::from(c) < 0x20
    };
    !only_dots(name) && !name.contains(forbidden)
}

/// Names such as `...` and `.. `: Windows may shorten them to `..`.
pub(super) fn only_dots(name: &str) -> bool {
    name.chars().all(|c| matches!(c, '.' | ' '))
}
