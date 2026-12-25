//! A folder added by the user to a finished report (SPEC-01 §4.4, SPEC-11
//! §4.13 «Добавить папку…»).

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::path::Path;

use sk_core::config::ScoringConfig;
use sk_core::env::Environment;
use sk_core::fs::{EntryKind, Exclusion, FsScanner, PathFilter, ReparseKind};
use sk_core::model::{Finding, FindingId, ScanReport, Target};
use sk_core::path::{eq_ci, starts_with_ci};
use sk_scan::ExcludeSet;
use sk_score::{
    coverage, default_selection, is_user_finding, merge_nested_with_user, sort_findings, totals,
    validate_config, Coverage, ALTERNATIVE_TAG, NESTED_TAG,
};

use crate::ScanPipeline;

/// What [`ScanPipeline::insert_user_finding`] did (SPEC-11 §4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserFindingOutcome {
    /// The finding is in the report and selected.
    Added {
        /// Its id.
        id: FindingId,
        /// Number of findings inside the folder that were not selected before
        /// and are now.
        also_selected: u32,
    },
    /// The report already had a finding for the whole folder; it is selected.
    AlreadyListed {
        /// Its id.
        id: FindingId,
    },
    /// A selected finding saves the whole folder already; nothing changed.
    AlreadyIncluded {
        /// The id of that finding, the closest one if there are several.
        parent: FindingId,
    },
}

impl ScanPipeline {
    /// Puts `finding` of [`Self::evaluate_single`] into a finished report and
    /// selects it, with the findings inside the folder (SPEC-01 §4.4; the
    /// cases are in SPEC-11 §4.13).
    ///
    /// With `AlreadyListed` and `AlreadyIncluded` the report does not change.
    /// A folder is included in a selected finding only if the backup reaches
    /// it: it is not dropped by the global exclusions (the built-in ones and
    /// `scan.exclude_globs`), and there is no link on the way to it, which is
    /// looked up in the file system. In doubt the folder is added.
    pub fn insert_user_finding(
        &self,
        report: &mut ScanReport,
        selection: &mut BTreeSet<FindingId>,
        finding: Finding,
        env: &Environment,
    ) -> UserFindingOutcome {
        if let Target::FileSet { resolved, .. } = &finding.target {
            if let Some(id) = listed(&report.findings, resolved) {
                selection.insert(id.clone());
                return UserFindingOutcome::AlreadyListed { id };
            }
            // Broken globs are reported by the scan, which then uses these.
            let excludes = ExcludeSet::with_user(env, &self.config().scan.exclude_globs)
                .unwrap_or_else(|_| ExcludeSet::builtin(env));
            let scanner = self.scanner_for(env);
            let parent = saving_parent(&report.findings, selection, resolved, &excludes, &*scanner);
            if let Some(parent) = parent {
                return UserFindingOutcome::AlreadyIncluded { parent };
            }
        }
        add(report, selection, finding, env, &self.config().scoring)
    }
}

/// Adds `finding` to the report and selects it.
fn add(
    report: &mut ScanReport,
    selection: &mut BTreeSet<FindingId>,
    mut finding: Finding,
    env: &Environment,
    cfg: &ScoringConfig,
) -> UserFindingOutcome {
    let id = finding.id.clone();
    finding.default_selected = true;

    let findings = &mut report.findings;
    let alternatives: HashSet<FindingId> = findings
        .iter()
        .filter(|f| has_tag(f, ALTERNATIVE_TAG))
        .map(|f| f.id.clone())
        .collect();
    let was_nested: HashSet<FindingId> = findings
        .iter()
        .filter(|f| has_tag(f, NESTED_TAG))
        .map(|f| f.id.clone())
        .collect();
    // Two findings with one id are not allowed: the new one replaces the old.
    if let Some(old) = findings.iter().position(|f| f.id == id) {
        finding.children.extend(findings.remove(old).children);
    }
    findings.push(finding);

    // Everything is nested anew: a finding has one parent, the closest.
    for f in findings.iter_mut() {
        f.tags.retain(|t| t != NESTED_TAG);
        f.children.retain(|c| alternatives.contains(c));
    }
    merge_nested_with_user(findings);
    let (cfg, _) = validate_config(cfg);
    for f in findings.iter_mut() {
        // What the user added stays selected by default, whatever it is.
        if was_nested.contains(&f.id) && !has_tag(f, NESTED_TAG) && !is_user_finding(f) {
            unnest(f, env, &cfg);
        }
    }
    let also_selected = select_inside(findings, selection, &id);
    selection.insert(id.clone());

    sort_findings(findings);
    report.totals = totals(findings, |f| f.default_selected);
    UserFindingOutcome::Added { id, also_selected }
}

/// The finding that holds everything in `folder` and starts there.
fn listed(findings: &[Finding], folder: &Path) -> Option<FindingId> {
    findings
        .iter()
        .filter(|f| !has_tag(f, ALTERNATIVE_TAG))
        .find(|f| {
            path_of(f).is_some_and(|p| eq_ci(p, folder))
                && coverage(&f.target, folder) == Coverage::Full
        })
        .map(|f| f.id.clone())
}

/// The closest selected finding of an outer folder that saves everything in
/// `folder`.
fn saving_parent(
    findings: &[Finding],
    selection: &BTreeSet<FindingId>,
    folder: &Path,
    excludes: &ExcludeSet,
    scanner: &dyn FsScanner,
) -> Option<FindingId> {
    findings
        .iter()
        .filter(|f| selection.contains(&f.id) && !has_tag(f, ALTERNATIVE_TAG))
        .filter_map(|f| path_of(f).map(|root| (f, root)))
        .filter(|(f, root)| {
            !eq_ci(root, folder)
                && coverage(&f.target, folder) == Coverage::Full
                && !excluded_below(excludes, root, folder)
                && is_walked_to(scanner, root, folder)
        })
        .max_by_key(|(_, root)| root.components().count())
        .map(|(f, _)| f.id.clone())
}

/// Whether the walk of `root` may skip `folder` or a folder on the way to it
/// because of the global exclusions. A conditional exclusion counts too: the
/// folder is then added, which saves too much rather than too little.
fn excluded_below(excludes: &ExcludeSet, root: &Path, folder: &Path) -> bool {
    let check = |set: &ExcludeSet, path: &Path| {
        set.check(path, path.file_name().unwrap_or(OsStr::new("")), true)
    };
    // `explicit_root` of SPEC-03 §4.5, as in the backup: a root inside an
    // excluded path is walked with the name exclusions only, unless its own
    // name is excluded.
    let names_only = excludes.names_only();
    let explicit_root = check(excludes, root) == Exclusion::Exclude
        && check(&names_only, root) != Exclusion::Exclude;
    let set = if explicit_root { &names_only } else { excludes };
    below(root, folder).any(|path| check(set, path) != Exclusion::Keep)
}

/// Whether `root` and everything below it down to `folder` is a folder the
/// walk enters: links are not followed, not even as the root, and what cannot
/// be read is not saved.
fn is_walked_to(scanner: &dyn FsScanner, root: &Path, folder: &Path) -> bool {
    let mut path = below(root, folder).chain(std::iter::once(root));
    path.all(|path| {
        scanner.metadata(path).is_ok_and(|meta| {
            matches!(
                meta.kind,
                EntryKind::Dir | EntryKind::Reparse(ReparseKind::CloudPlaceholder)
            )
        })
    })
}

/// `folder` and the folders above it that lie below `root`.
fn below<'a>(root: &'a Path, folder: &'a Path) -> impl Iterator<Item = &'a Path> {
    folder
        .ancestors()
        .take_while(move |path| !eq_ci(path, root))
}

/// Selects the findings under the folder of `id`, except alternatives, and
/// returns how many were not selected. Those that are not nested are excluded
/// from an enclosing `Unknown` or `Cache` folder (SPEC-09 FR-09-03), so they
/// are selected by default as well: otherwise a reset of the selection would
/// leave a part of the user's folder out.
fn select_inside(
    findings: &mut [Finding],
    selection: &mut BTreeSet<FindingId>,
    id: &FindingId,
) -> u32 {
    let folder = findings.iter().find(|f| f.id == *id).and_then(path_of);
    let Some(folder) = folder.map(Path::to_path_buf) else {
        return 0;
    };
    let mut count = 0;
    for f in findings.iter_mut() {
        let inside = path_of(f).is_some_and(|p| starts_with_ci(p, &folder) && !eq_ci(p, &folder));
        if !inside || has_tag(f, ALTERNATIVE_TAG) {
            continue;
        }
        if !has_tag(f, NESTED_TAG) {
            f.default_selected = true;
        }
        if selection.insert(f.id.clone()) {
            count += 1;
        }
    }
    count
}

/// The default selection (SPEC-09 §4.7) of a finding that is nested no more.
fn unnest(f: &mut Finding, env: &Environment, cfg: &ScoringConfig) {
    let decision = default_selection(f, env, cfg);
    f.default_selected = decision.selected;
    if let Some(tag) = decision.reason_tag {
        if !has_tag(f, tag) {
            f.tags.push(tag.to_owned());
            f.tags.sort();
        }
    }
}

fn has_tag(f: &Finding, tag: &str) -> bool {
    f.tags.iter().any(|t| t == tag)
}

/// Path of a file system target.
fn path_of(f: &Finding) -> Option<&Path> {
    match &f.target {
        Target::FileSet { resolved, .. } | Target::File { resolved, .. } => Some(resolved),
        Target::Registry { .. } | Target::SystemExport { .. } => None,
    }
}
