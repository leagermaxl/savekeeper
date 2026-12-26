//! Commands on a state without a window and without a data folder.

use sk_core::model::{Category, Finding, ScanReport};
use tauri::async_runtime::block_on;

use super::*;
use crate::jobs::test_page::Page;
use crate::test_report::{finding, report, sized};

fn page(report: Option<ScanReport>) -> Page {
    let state = AppState::new(Err(CmdError::new("no_data_dir")), None);
    if let Some(report) = report {
        let selection = recommended(&report);
        state.open_report(report, selection);
    }
    Page::new(state)
}

fn change(finding: &Finding, selected: bool) -> SelectionChange {
    SelectionChange {
        id: finding.id.clone(),
        selected,
    }
}

fn update(page: &Page, changes: Vec<SelectionChange>) -> SelectionTotals {
    block_on(update_selection(page.state(), changes)).unwrap()
}

fn selected(page: &Page) -> BTreeSet<FindingId> {
    block_on(get_selection(page.state())).unwrap().selected
}

#[test]
fn a_selection_is_changed_and_reset() {
    let mut keys = sized(r"{HOME}\.ssh", Category::Credentials, 10);
    keys.default_selected = true;
    let videos = sized(r"{HOME}\Videos", Category::UserFiles, 1000);
    let scan = report(vec![keys.clone(), videos.clone()]);
    let scan_id = scan.scan_id;
    let page = page(Some(scan));

    let start = block_on(get_selection(page.state())).unwrap();
    assert_eq!(start.scan_id, scan_id);
    assert_eq!(start.selected, BTreeSet::from([keys.id.clone()]));
    let recommended = SelectionTotals {
        selected_count: 1,
        selected_bytes: 10,
        sensitive_selected: 1,
        elevation_needed: 0,
    };
    assert_eq!(start.totals, recommended);

    let totals = update(&page, vec![change(&videos, true), change(&keys, false)]);
    let only_videos = SelectionTotals {
        selected_count: 1,
        selected_bytes: 1000,
        ..SelectionTotals::default()
    };
    assert_eq!(totals, only_videos);
    let now = block_on(get_selection(page.state())).unwrap();
    assert_eq!(now.selected, BTreeSet::from([videos.id]));
    assert_eq!(now.totals, only_videos);

    let totals = block_on(reset_selection(page.state())).unwrap();
    assert_eq!(totals, recommended);
    assert_eq!(selected(&page), BTreeSet::from([keys.id]));
}

#[test]
fn unknown_findings_are_ignored_and_the_last_change_wins() {
    let known = sized(r"{HOME}\Music", Category::UserFiles, 5);
    let foreign = finding(r"{HOME}\foreign", Category::UserFiles);
    let page = page(Some(report(vec![known.clone()])));
    let totals = update(
        &page,
        vec![
            change(&foreign, true),
            change(&known, true),
            change(&foreign, false),
        ],
    );
    assert_eq!(totals.selected_count, 1);
    assert_eq!(selected(&page), BTreeSet::from([known.id.clone()]));

    let totals = update(&page, vec![change(&known, true), change(&known, false)]);
    assert_eq!(totals, SelectionTotals::default());
    let totals = update(&page, vec![]);
    assert_eq!(totals, SelectionTotals::default());
}

/// The parent of a nested finding does not touch it: the page shows it as a part of the parent.
#[test]
fn a_nested_finding_keeps_its_own_state() {
    let mut nested = sized(r"{HOME}\Dev\app", Category::DevEnvironment, 40);
    nested.tags.push("nested".to_owned());
    let mut parent = sized(r"{HOME}\Dev", Category::DevEnvironment, 100);
    parent.children = vec![nested.id.clone()];
    let page = page(Some(report(vec![parent.clone(), nested.clone()])));

    update(&page, vec![change(&nested, true)]);
    let totals = update(&page, vec![change(&parent, true)]);
    assert_eq!((totals.selected_count, totals.selected_bytes), (1, 100));
    let totals = update(&page, vec![change(&parent, false)]);
    assert_eq!((totals.selected_count, totals.selected_bytes), (1, 40));
    assert_eq!(selected(&page), BTreeSet::from([nested.id]));
}

#[test]
fn without_a_report_there_is_no_selection() {
    let page = page(None);
    let error = CmdError::new("no_report");
    assert_eq!(block_on(get_selection(page.state())), Err(error.clone()));
    assert_eq!(
        block_on(update_selection(page.state(), vec![])),
        Err(error.clone())
    );
    assert_eq!(block_on(reset_selection(page.state())), Err(error));
}

/// SPEC-11 §8: a group of any size at once.
#[test]
fn a_hundred_thousand_findings() {
    let findings: Vec<_> = (0..100_000)
        .map(|n| sized(&format!(r"{{HOME}}\{n}"), Category::UserFiles, 1))
        .collect();
    let all = findings.iter().map(|finding| change(finding, true));
    let all: Vec<_> = all.collect();
    let page = page(Some(report(findings)));
    let start = std::time::Instant::now();
    let totals = update(&page, all);
    // Shown with `--nocapture`: a limit would depend on the load of the computer.
    println!("100 000 changes: {:?}", start.elapsed());
    assert_eq!(
        (totals.selected_count, totals.selected_bytes),
        (100_000, 100_000)
    );
}
