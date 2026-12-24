//! Facts of the scan report for the `checklist` exporter (SPEC-06 §4.7).

use std::collections::BTreeSet;

use serde_json::{json, Value};
use sk_core::model::{Category, Finding, FindingId, Target};

use crate::estimate::without_nested;

/// Exporter of repositories with unsaved work (SPEC-07 §4.4.4).
const GIT_BUNDLE: &str = "git-bundle";

/// Tag of a repository with changes that are on no server (SPEC-07 §4.4.3).
const TAG_UNSAVED: &str = "git-unsaved";

/// `AppRef.id` of the browsers of `rules/browsers.yaml` (SPEC-04 §4.7.1); the mail
/// client in that file is not one.
pub(super) const BROWSERS: &[&str] = &[
    "chrome", "edge", "brave", "vivaldi", "opera", "yandex", "firefox",
];

/// `params` of the `checklist` export for the selected `findings`.
///
/// The files are copied after the exports, so the cloud-only files among them are
/// taken from the scan (`stats.cloud_only_files`); `skipped_cloud_only` are those
/// the exports before the checklist have met.
pub(super) fn checklist_params(
    findings: &[Finding],
    selection: &BTreeSet<FindingId>,
    skipped_cloud_only: u64,
) -> Value {
    let selected: Vec<&Finding> = findings
        .iter()
        .filter(|f| selection.contains(&f.id))
        .collect();
    let browser = |f: &&Finding| {
        f.app
            .as_ref()
            .is_some_and(|app| BROWSERS.contains(&app.id.as_str()))
    };
    let cloud_only = without_nested(&selected)
        .iter()
        .filter_map(|f| f.stats.as_ref())
        .fold(skipped_cloud_only, |sum, stats| {
            sum.saturating_add(stats.cloud_only_files)
        });
    json!({
        "credentials": selected.iter().any(|f| f.category == Category::Credentials),
        "browsers": selected.iter().any(browser),
        "unpushed_repos": unsaved_repos(&selected),
        "cloud_only_files": cloud_only,
    })
}

/// Repositories with unsaved work that are saved as files, as a bundle or both ways;
/// each is counted once.
fn unsaved_repos(selected: &[&Finding]) -> usize {
    let repos: Vec<&Finding> = selected
        .iter()
        .copied()
        .filter(|f| f.tags.iter().any(|tag| tag == TAG_UNSAVED))
        .collect();
    let bundles = selected
        .iter()
        .filter(|f| {
            matches!(&f.target, Target::SystemExport { exporter_id, .. } if exporter_id == GIT_BUNDLE)
        })
        .filter(|f| !repos.iter().any(|repo| repo.children.contains(&f.id)))
        .count();
    repos.len() + bundles
}
