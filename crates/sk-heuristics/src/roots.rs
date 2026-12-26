//! Which roots the shared walk of H-USR and H-GIT starts from (SPEC-07
//! §4.3.1): the drives, by default or chosen by the user (FR-07-11), and the
//! roots given by the user.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sk_core::env::{DriveBus, DriveInfo, DriveKind, KnownFolder};
use sk_core::fs::FsError;
use sk_core::model::{IssueSeverity, ScanIssue};
use sk_core::path::{eq_ci, starts_with_ci};
use sk_core::privacy::redact_path;

use crate::collector::COLLECTOR_ID;
use crate::heuristic::HeuristicContext;
use crate::usr::STANDARD_FOLDERS;
use crate::walk_tree::RootsWalk;

#[cfg(test)]
#[path = "roots_tests.rs"]
mod tests;

/// Issue: a chosen drive is not on this computer or is gone.
const ISSUE_DRIVE_MISSING: &str = "issue.scan.drive_missing";
/// Issue: a standard user folder lies on a drive that is not walked.
const ISSUE_FOLDER_NOT_SEARCHED: &str = "heuristic.folder_not_searched";

/// The roots of the walk and what could not become one.
pub(crate) struct Selection {
    /// Sorted by path, without duplicates; roots inside other roots are
    /// sorted out by the walk.
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) issues: Vec<ScanIssue>,
    /// Drives of an explicit choice that were there when it was made.
    chosen: Vec<char>,
}

/// Selects the roots: the drives, the user's `extra` roots and the standard
/// user folders on USB and removable drives.
///
/// - `choice = None`: the fixed drives that are not on USB, or with
///   `usr.scan_all_fixed_drives = false` none of them.
/// - `choice = Some`: these drives, of any kind.
/// - The system drive (the one of `{WINDIR}`) is always added. Only an
///   environment without any drives and without a choice gives `extra` alone.
///
/// A standard user folder on a drive that is left out is walked on its own if
/// the user did not choose the drives, otherwise it is reported.
pub(crate) fn select_roots(
    hctx: &HeuristicContext<'_>,
    choice: Option<&[char]>,
    extra: &[PathBuf],
) -> Selection {
    let env = hctx.env;
    let all_fixed = hctx.cfg.usr.scan_all_fixed_drives;
    let present: BTreeMap<char, &DriveInfo> = env
        .drives
        .iter()
        .map(|d| (d.letter.to_ascii_uppercase(), d))
        .collect();
    let system = env.known_folder(KnownFolder::WinDir).and_then(drive_letter);

    let mut issues = Vec::new();
    let mut drives: BTreeSet<char> = match choice {
        Some(letters) => {
            let wanted: BTreeSet<char> = letters.iter().map(char::to_ascii_uppercase).collect();
            let (found, missing): (BTreeSet<char>, BTreeSet<char>) = wanted
                .into_iter()
                .partition(|l| present.contains_key(l) || system == Some(*l));
            issues.extend(missing.into_iter().map(drive_missing));
            found
        }
        None if all_fixed => present
            .iter()
            .filter(|(_, d)| d.kind == DriveKind::Fixed && d.bus != DriveBus::Usb)
            .map(|(&letter, _)| letter)
            .collect(),
        None => BTreeSet::new(),
    };
    if choice.is_some() || !present.is_empty() {
        drives.extend(system);
    }

    let mut roots: Vec<PathBuf> = drives.iter().map(|&l| drive_root(l)).collect();
    roots.extend(extra.iter().cloned());
    for folder in STANDARD_FOLDERS.iter().filter_map(|&f| env.known_folder(f)) {
        let Some((letter, drive)) = drive_letter(folder).and_then(|l| present.get_key_value(&l))
        else {
            continue;
        };
        if roots.iter().any(|r| starts_with_ci(folder, r)) || hctx.claimed.covers(folder) {
            continue;
        }
        let local = matches!(drive.kind, DriveKind::Fixed | DriveKind::Removable);
        if choice.is_none() && all_fixed && local {
            roots.push(folder.to_path_buf());
        } else {
            issues.push(ScanIssue {
                path: Some(redact_path(folder, env)),
                ..drive_issue(ISSUE_FOLDER_NOT_SEARCHED, *letter)
            });
        }
    }
    roots.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    roots.dedup_by(|a, b| eq_ci(a, b));
    Selection {
        roots,
        issues,
        chosen: choice.map_or_else(Vec::new, |_| drives.into_iter().collect()),
    }
}

impl Selection {
    /// Issues of the chosen drives that were gone when `walk` came to them:
    /// the walk itself skips a missing root silently.
    pub(crate) fn gone(&self, hctx: &HeuristicContext<'_>, walk: &RootsWalk) -> Vec<ScanIssue> {
        if walk.cancelled {
            return Vec::new();
        }
        self.chosen
            .iter()
            .filter(|&&letter| {
                let root = drive_root(letter);
                !walk.roots.iter().any(|r| eq_ci(&r.path, &root))
                    && matches!(hctx.scanner.metadata(&root), Err(FsError::NotFound))
            })
            .map(|&letter| drive_missing(letter))
            .collect()
    }
}

fn drive_missing(letter: char) -> ScanIssue {
    drive_issue(ISSUE_DRIVE_MISSING, letter)
}

/// A warning with the argument `drive`: the letter alone.
fn drive_issue(key: &str, letter: char) -> ScanIssue {
    ScanIssue {
        severity: IssueSeverity::Warning,
        source: COLLECTOR_ID.to_owned(),
        path: None,
        message_key: key.to_owned(),
        message_args: BTreeMap::from([("drive".to_owned(), letter.to_string())]),
    }
}

fn drive_root(letter: char) -> PathBuf {
    PathBuf::from(format!("{letter}:\\"))
}

/// Uppercase drive letter of `X:\…` or `\\?\X:\…`, read from the text so that
/// it works on every platform.
fn drive_letter(path: &Path) -> Option<char> {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => {
            Some(letter.to_ascii_uppercase())
        }
        _ => None,
    }
}
