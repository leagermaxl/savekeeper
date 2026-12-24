//! Tests of the facts for the checklist (SPEC-06 §4.7).

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::json;
use sk_core::model::{AppKind, AppRef, TargetStats};

use super::facts::{checklist_params, BROWSERS};
use super::test_util::{export_with, finding};
use super::*;
use sk_core::model::Category;

fn folder(name: &str) -> Finding {
    let target = Target::FileSet {
        root: PathTemplate::parse(&format!(r"{{HOME}}\{name}")).unwrap(),
        resolved: PathBuf::from(name),
        include: vec![],
        exclude: vec![],
    };
    finding(target, Category::AppData)
}

fn with_app(mut finding: Finding, id: &str) -> Finding {
    finding.app = Some(AppRef {
        id: id.to_owned(),
        name: id.to_owned(),
        kind: AppKind::Application,
        source_ids: BTreeMap::new(),
        installed: None,
        process_names: vec![],
    });
    finding
}

fn with_cloud(mut finding: Finding, files: u64) -> Finding {
    finding.stats = Some(TargetStats {
        total_bytes: 0,
        file_count: files,
        dir_count: 0,
        newest_mtime: None,
        oldest_mtime: None,
        locked_files: 0,
        cloud_only_bytes: 0,
        cloud_only_files: files,
        largest_file_bytes: None,
        truncated: false,
    });
    finding
}

fn params(findings: &[Finding], unselected: &[&Finding]) -> serde_json::Value {
    let selection = findings
        .iter()
        .filter(|f| !unselected.iter().any(|u| u.id == f.id))
        .map(|f| f.id.clone())
        .collect();
    checklist_params(findings, &selection, 0)
}

#[test]
fn nothing_selected_is_no_facts() {
    let mut keys = with_app(folder("keys"), "chrome");
    keys.category = Category::Credentials;
    keys.tags = vec!["git-unsaved".to_owned()];
    let keys = with_cloud(keys, 3);
    let none = json!({
        "credentials": false, "browsers": false, "unpushed_repos": 0, "cloud_only_files": 0
    });
    assert_eq!(params(std::slice::from_ref(&keys), &[&keys]), none);
    let all = json!({
        "credentials": true, "browsers": true, "unpushed_repos": 1, "cloud_only_files": 3
    });
    assert_eq!(params(&[keys], &[]), all);
}

#[test]
fn mail_client_is_not_a_browser() {
    let mail = with_app(folder("mail"), "thunderbird");
    assert_eq!(params(&[mail], &[])["browsers"], false);
}

/// A new browser in `rules/browsers.yaml` must get into the list.
#[test]
fn browsers_are_those_of_the_rules() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/browsers.yaml");
    let rules = std::fs::read_to_string(path).unwrap();
    let ids: Vec<&str> = rules
        .lines()
        .filter_map(|line| line.trim().strip_prefix("app: { id: "))
        .filter_map(|rest| rest.split(',').next())
        .filter(|id| *id != "thunderbird")
        .collect();
    assert_eq!(ids, BROWSERS);
}

#[test]
fn a_repository_is_counted_once() {
    let bundle = |name: &str| export_with("git-bundle", json!({ "repo": name }));
    let repo = |name: &str| {
        let mut repo = folder(name);
        repo.tags = vec!["git".to_owned(), "git-unsaved".to_owned()];
        repo.children = vec![bundle(name).id];
        repo
    };
    let mut clean = folder("clean");
    clean.tags = vec!["git".to_owned(), "git-clean".to_owned()];
    // `both` as files and as a bundle, `files` and `bundled` one way, `none` not at all.
    let findings = [
        repo("both"),
        bundle("both"),
        repo("files"),
        bundle("files"),
        repo("bundled"),
        bundle("bundled"),
        repo("none"),
        bundle("none"),
        clean,
    ];
    let unselected = [&findings[3], &findings[4], &findings[6], &findings[7]];
    assert_eq!(params(&findings, &unselected)["unpushed_repos"], 3);
}

#[test]
fn cloud_only_files_of_nested_findings_are_counted_once() {
    let mut nested = with_cloud(folder("a/b"), 2);
    nested.tags = vec!["nested".to_owned()];
    let mut parent = with_cloud(folder("a"), 5);
    parent.children = vec![nested.id.clone()];
    let other = with_cloud(folder("c"), 1);
    let findings = [parent, nested, other];
    assert_eq!(params(&findings, &[])["cloud_only_files"], 6);
    assert_eq!(params(&findings, &[&findings[0]])["cloud_only_files"], 3);
}
