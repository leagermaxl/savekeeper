use std::collections::BTreeSet;
use std::path::Path;

use sk_core::model::Finding;
use tauri::async_runtime::block_on;

use super::*;
use crate::jobs::test_page::Page;
use crate::state::ConfigFileState;
use crate::test_report::{report, sized, summary};
use crate::test_state::state;

const FOLDER: &str = r"{LOCALAPPDATA}\Folder";
const OTHER: &str = r"{LOCALAPPDATA}\Other";

/// A page with an open report: an unknown folder and a known one, both selected.
fn page(state: AppState) -> (Page, Vec<Finding>) {
    let findings = vec![
        sized(FOLDER, Category::Unknown, 5),
        sized(OTHER, Category::UserFiles, 7),
    ];
    let mut report = report(findings.clone());
    report.unknown_summaries = vec![summary(FOLDER)];
    let selection = findings.iter().map(|finding| finding.id.clone()).collect();
    state.open_report(report, selection);
    (Page::new(state), findings)
}

fn ignore(page: &Page, finding: &Finding) -> Result<SelectionTotals, CmdError> {
    block_on(ignore_unknown(page.state(), finding.id.clone()))
}

fn is_there(page: &Page, finding: &Finding) -> bool {
    let report = page.state().report().unwrap();
    let selection = page.state().selection.read().unwrap().clone();
    let listed = report.findings.contains(finding);
    assert_eq!(selection.contains(&finding.id), listed);
    assert_eq!(!report.unknown_summaries.is_empty(), listed);
    listed
}

fn ignored(dir: &Path) -> Vec<String> {
    let config = std::fs::read_to_string(dir.join("savekeeper.config.json")).unwrap();
    let config: sk_core::config::Config = serde_json::from_str(&config).unwrap();
    config.scan.ignored_templates
}

#[test]
fn an_ignored_folder_leaves_the_report_and_the_next_scans() {
    let dir = tempfile::tempdir().unwrap();
    let (page, findings) = page(state(dir.path()));
    let totals = ignore(&page, &findings[0]).unwrap();
    assert_eq!((totals.selected_count, totals.selected_bytes), (1, 7));
    assert!(!is_there(&page, &findings[0]));
    assert_eq!(page.state().report().unwrap().totals.all.count, 1);
    assert_eq!(ignored(dir.path()), [FOLDER]);

    // It is gone, and the other one is known.
    for finding in &findings {
        let error = ignore(&page, finding).unwrap_err();
        assert_eq!(error, CmdError::new("not_unknown"));
    }
    assert_eq!(ignored(dir.path()), [FOLDER]);
}

/// Added by hand after it was ignored, and ignored again.
#[test]
fn a_folder_is_remembered_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = sk_core::config::Config::default();
    config.scan.ignored_templates = vec![FOLDER.to_lowercase()];
    let (page, findings) = page(crate::test_state::state_with(dir.path(), config));
    ignore(&page, &findings[0]).unwrap();
    let config = page.state().config();
    assert_eq!(config.scan.ignored_templates, [FOLDER.to_lowercase()]);
    assert!(!is_there(&page, &findings[0]));
}

#[test]
fn a_read_only_config_does_not_keep_the_folder_in_the_report() {
    let dir = tempfile::tempdir().unwrap();
    let (page, findings) = page(AppState {
        config_file: ConfigFileState::Newer,
        ..state(dir.path())
    });
    let error = ignore(&page, &findings[0]).unwrap_err();
    assert_eq!(error, CmdError::new("config_read_only"));
    assert!(!is_there(&page, &findings[0]));
    assert!(page.state().config().scan.ignored_templates.is_empty());
}

#[test]
fn nothing_changes_if_the_config_was_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("savekeeper.config.json.tmp")).unwrap();
    let (page, findings) = page(state(dir.path()));
    let error = ignore(&page, &findings[0]).unwrap_err();
    assert_eq!(error.code, "config_save_failed");
    assert!(error.journal_id.is_some());
    assert!(is_there(&page, &findings[0]));
    assert!(page.state().config().scan.ignored_templates.is_empty());
}

#[test]
fn without_a_report_there_is_nothing_to_change() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let id = sized(FOLDER, Category::Unknown, 5).id;
    let error = block_on(ignore_unknown(page.state(), id)).unwrap_err();
    assert_eq!(error, CmdError::new("no_report"));
    let add = add_user_finding(page.handle().clone(), page.state(), "x".to_owned());
    assert_eq!(block_on(add), Err(CmdError::new("no_report")));
    assert_eq!(*page.state().selection.read().unwrap(), BTreeSet::new());
}
