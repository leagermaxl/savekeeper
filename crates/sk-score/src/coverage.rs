//! How much of a folder a finding saves, for the folders the user adds by
//! hand (SPEC-01 §4.4 `insert_user_finding`, SPEC-11 §4.13).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use globset::GlobBuilder;
use sk_core::model::{EvidenceSource, Finding, FindingId, Target};
use sk_core::path::starts_with_ci;

use crate::nested::{absorb, merge_nested_with, split, Matcher, NESTED_TAG, VIA_ARG};
use crate::select::ALTERNATIVE_TAG;

/// How much of a folder a target holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    /// The folder is not in the target (SPEC-09 §4.4, «Покрытие»): it lies
    /// elsewhere, `include` does not select all of it or `exclude` drops it.
    None,
    /// The folder is in the target, but `exclude` may drop something in it.
    Partial,
    /// The target holds everything in the folder.
    Full,
}

/// How much of the folder `folder` the `FileSet` `target` holds; other
/// targets hold no folder. `folder` may be the root of the target.
///
/// Decided by the globs alone, with no look at the files, and in doubt
/// `Partial`: a glob that could match below `folder` counts even if nothing
/// matches it now. The global exclusions of the scan are not considered.
pub fn coverage(target: &Target, folder: &Path) -> Coverage {
    let Target::FileSet {
        resolved, exclude, ..
    } = target
    else {
        return Coverage::None;
    };
    let (root, _) = split(resolved);
    let (keys, names) = split(folder);
    if !keys.starts_with(&root) {
        return Coverage::None;
    }
    let rel = &names[root.len()..];
    let matcher = Matcher::new(target);
    let inside = if rel.is_empty() {
        matcher.includes("", true)
    } else {
        matcher.encloses(&rel.join("/"), true)
    };
    if !inside {
        Coverage::None
    } else if exclude.iter().any(|glob| may_match_below(glob, rel)) {
        Coverage::Partial
    } else {
        Coverage::Full
    }
}

/// Whether `glob` could match a path below the folder with the components
/// `rel`: its leading segments match them. A `**` segment and a segment that
/// is not a glob on its own (`{a/b,c}` cut at its `/`) match anything.
fn may_match_below(glob: &str, rel: &[String]) -> bool {
    let glob = glob.replace('\\', "/");
    let mut segments = glob.split('/');
    for name in rel {
        let segment = match segments.next() {
            None | Some("**") => return true,
            Some(segment) => segment,
        };
        let Ok(segment) = GlobBuilder::new(segment)
            .case_insensitive(true)
            .literal_separator(true)
            .build()
        else {
            return true;
        };
        if !segment.compile_matcher().is_match(name) {
            return false;
        }
    }
    true
}

/// Nests every other `FileSet` on the path of the finding `parent` into it.
///
/// For a `parent` that holds its whole folder and is saved because the user
/// chose it: the other sets on that path are parts of it, whatever their
/// category. [`merge_nested`](crate::merge_nested) alone decides by the ids
/// which of two sets on one path is the parent and never nests an important
/// one into an unimportant one (SPEC-09 §5), so the files would be counted
/// twice. A set nested elsewhere is moved; `alternative` findings are not
/// touched. Called after `merge_nested`.
pub(crate) fn nest_same_path(findings: &mut [Finding], parent: &FindingId) {
    let keys_of = |f: &Finding| match &f.target {
        Target::FileSet { resolved, .. } => Some(split(resolved).0),
        _ => None,
    };
    let Some(p) = findings.iter().position(|f| f.id == *parent) else {
        return;
    };
    let Some(path) = keys_of(&findings[p]) else {
        return;
    };
    for i in 0..findings.len() {
        let other = &findings[i];
        let skip = i == p
            || other.tags.iter().any(|t| t == ALTERNATIVE_TAG)
            || other.children.contains(parent)
            || findings[p].children.contains(&other.id)
            || keys_of(other).is_none_or(|keys| keys != path);
        if skip {
            continue;
        }
        let id = other.id.clone();
        for f in findings.iter_mut() {
            f.children.retain(|c| *c != id);
        }
        findings[i].tags.retain(|t| t != NESTED_TAG);
        absorb(findings, p, i);
        findings[i].tags.sort();
    }
    findings[p].children.sort();
}

/// How `merge_nested_with` treats a finding in a folder of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InUserFolder {
    /// Nested into the closest parent even if FR-09-03 would exclude it.
    Nest,
    /// Neither nested nor excluded.
    Leave,
}

/// Whether the user added the finding by hand: evidence `via` a nested one is
/// not its own.
pub fn is_user_finding(f: &Finding) -> bool {
    f.evidence
        .iter()
        .any(|e| e.source == EvidenceSource::User && !e.message_args.contains_key(VIA_ARG))
}

/// [`merge_nested`](crate::merge_nested) for a report with folders added by
/// the user ([`is_user_finding`]); without them the result is the same.
///
/// FR-09-03 takes the whole folder of an important finding out of an
/// unimportant one. Inside a folder of the user that would lose files:
/// - a `FileSet` that does not hold its whole folder ([`Coverage::Full`]) is
///   nested into the closest parent whatever the categories, so nothing is
///   excluded for it, neither from the user's folder nor from outer ones;
/// - an `alternative` `FileSet` is left alone: it is not selected.
///
/// A finding that holds its whole folder is still taken out and has to be
/// selected with the user's folder. Sets on the path of a user finding are
/// nested into it.
pub fn merge_nested_with_user(findings: &mut [Finding]) {
    let users: Vec<(FindingId, PathBuf)> = findings
        .iter()
        .filter(|f| is_user_finding(f))
        .filter_map(|f| match &f.target {
            Target::FileSet { resolved, .. } => Some((f.id.clone(), resolved.clone())),
            _ => None,
        })
        .collect();
    let mut special = HashMap::new();
    for f in findings.iter() {
        let Target::FileSet { resolved, .. } = &f.target else {
            continue;
        };
        let inside = users
            .iter()
            .any(|(id, folder)| *id != f.id && starts_with_ci(resolved, folder));
        if !inside {
            continue;
        }
        if f.tags.iter().any(|t| t == ALTERNATIVE_TAG) {
            special.insert(f.id.clone(), InUserFolder::Leave);
        } else if coverage(&f.target, resolved) != Coverage::Full {
            special.insert(f.id.clone(), InUserFolder::Nest);
        }
    }
    merge_nested_with(findings, &special);
    for (id, _) in &users {
        nest_same_path(findings, id);
    }
}
