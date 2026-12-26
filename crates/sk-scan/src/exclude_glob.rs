//! User exclusions (`scan.exclude_globs`) as the settings screen edits them
//! (SPEC-03 §4.6, SPEC-11 §4.16): a picked folder is stored as an escaped glob
//! and shown as a folder again, a typed glob is checked before it is saved.

use std::path::{Component, Path, PathBuf, MAIN_SEPARATOR};

use thiserror::Error;

use crate::exclude::{glob_path, plain_path, user_glob_sets};

/// Why a glob cannot be used as an exclusion.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ExcludeGlobError {
    /// The glob does not parse.
    #[error("invalid glob: {0}")]
    Syntax(#[from] globset::Error),
    /// The glob would exclude every file.
    #[error("the glob matches every file")]
    MatchesEverything,
}

/// Unlikely `(folder, file name)` pairs that stand for "any file" in
/// [`check_exclude_glob`]. They have no character in common except the dot, so
/// a glob asking for a certain character (`*e*`, `*7*`) misses one of them.
const PROBES: [(&str, &str); 2] = [("qzxjvk", "wqzjxv.kq"), ("70394815", "4826.9153")];

/// The glob that excludes `folder` and everything below it, for
/// `scan.exclude_globs`.
///
/// `folder` is an absolute path. Glob characters in it are escaped; the
/// `\\?\` prefix and a trailing separator are dropped. The separator stays
/// where the glob would mean something else without it: in a drive root
/// (`D:\`) and after a name ending with a space, which would be trimmed.
pub fn folder_exclude_glob(folder: &Path) -> String {
    let path = plain_path(folder);
    let keep_separator = !path.contains('/') || path.ends_with(char::is_whitespace);
    let mut glob = globset::escape(&path);
    if keep_separator {
        glob.push('/');
    }
    if cfg!(windows) {
        glob = glob.replace('/', r"\");
    }
    glob
}

/// The folder that `glob` excludes, if it names exactly one folder: the
/// inverse of [`folder_exclude_glob`], also for paths typed by hand.
///
/// `None` for a pattern, a glob for names (`*.iso`, `node_modules`), a
/// relative path and a glob with an error.
pub fn folder_of_exclude_glob(glob: &str) -> Option<PathBuf> {
    let glob = glob.trim();
    if !glob.contains(['/', '\\']) {
        return None;
    }
    let mut path = String::with_capacity(glob.len());
    let mut chars = glob.chars();
    while let Some(c) = chars.next() {
        match c {
            '*' | '?' | '{' | '}' => return None,
            // Only a class of one character is a literal: `[[]`, `[]]`.
            '[' => match (chars.next()?, chars.next()?) {
                ('!' | '^' | '/' | '\\', _) => return None,
                (literal, ']') => path.push(literal),
                _ => return None,
            },
            '/' | '\\' => path.push(MAIN_SEPARATOR),
            c => path.push(c),
        }
    }
    // Drops trailing separators.
    let folder: PathBuf = Path::new(&path).components().collect();
    if !folder.is_absolute() || folder.components().any(|c| c == Component::ParentDir) {
        return None;
    }
    // Never name a folder that the glob does not really exclude.
    let (_, paths) = user_glob_sets(&[glob.to_owned()]).ok()?;
    paths?.is_match(glob_path(&folder)).then_some(folder)
}

/// Checks a glob before it is added to `scan.exclude_globs`.
///
/// An empty glob is accepted: `ExcludeSet::with_user` skips it. A whole drive
/// (`D:\**`) is accepted too, unlike a glob covering every drive.
pub fn check_exclude_glob(glob: &str) -> Result<(), ExcludeGlobError> {
    let (names, paths) = user_glob_sets(&[glob.to_owned()])?;
    let every_name = names.is_some_and(|set| PROBES.iter().all(|(_, name)| set.is_match(name)));
    let every_path = paths.is_some_and(|set| {
        let under = |root: &str| {
            PROBES
                .iter()
                .all(|(dir, name)| set.is_match(format!("{root}/{dir}/{dir}/{name}")))
        };
        // `A:` and `B:` are floppy drives: `[c-z]:\**` is everything as well.
        ('c'..='z').all(|drive| under(&format!("{drive}:"))) || (cfg!(not(windows)) && under(""))
    });
    if every_name || every_path {
        return Err(ExcludeGlobError::MatchesEverything);
    }
    Ok(())
}

#[cfg(test)]
#[path = "exclude_glob_tests.rs"]
mod tests;
