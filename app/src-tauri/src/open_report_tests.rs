use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use sk_core::model::Category;
use tauri::async_runtime::block_on;

use super::*;
use crate::test_report::{report, sized, summary};
use crate::test_state::state;

const FOLDER: &str = r"{HOME}\Folder";
const OTHER: &str = r"{HOME}\Other";

fn unknown(template: &str, bytes: u64) -> Finding {
    sized(template, Category::Unknown, bytes)
}

/// A program with an open report of `findings` that has its file.
fn opened(dir: &Path, findings: Vec<Finding>) -> (Arc<AppState>, Uuid) {
    let state = state(dir);
    let scans = state.data_dir.as_ref().unwrap().scans();
    std::fs::create_dir_all(&scans).unwrap();
    let report = report(findings);
    let scan = report.scan_id;
    state.open_report(report, BTreeSet::new());
    (Arc::new(state), scan)
}

fn edit<T: Send + 'static>(
    state: &AppState,
    scan: Uuid,
    edit: impl Fn(&mut ScanReport, &mut BTreeSet<FindingId>) -> T + Send + Sync + 'static,
) -> Result<T, EditError> {
    block_on(state.edit_report(scan, &CancellationToken::new(), edit))
}

fn saved(state: &AppState, scan: Uuid) -> Option<ScanReport> {
    let scans = state.data_dir.as_ref().unwrap().scans();
    let text = std::fs::read_to_string(scans.join(format!("{scan}.json"))).ok()?;
    Some(serde_json::from_str(&text).unwrap())
}

#[test]
fn a_change_gets_into_the_memory_and_into_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let folder = unknown(FOLDER, 5);
    let (state, scan) = opened(dir.path(), vec![folder.clone(), unknown(OTHER, 7)]);
    let id = folder.id.clone();
    let result = edit(&state, scan, move |report, selection| {
        report.findings.retain(|finding| finding.id == id);
        selection.insert(id.clone());
        7
    });
    assert_eq!(result, Ok(7));
    let open = state.report().unwrap();
    assert_eq!(open.findings, std::slice::from_ref(&folder));
    assert_eq!(saved(&state, scan).as_ref(), Some(&*open));
    assert!(state.selection.read().unwrap().contains(&folder.id));
    state.selection_files.write_all();
    let scans = state.data_dir.as_ref().unwrap().scans();
    let selection = sk_engine::read_selection(&scans, scan).unwrap().unwrap();
    assert_eq!(selection, BTreeSet::from([folder.id]));
}

/// The change also proves that no lock is held while `edit` works.
#[test]
fn a_tick_made_during_the_change_is_not_lost() {
    let dir = tempfile::tempdir().unwrap();
    let (folder, other) = (unknown(FOLDER, 5), unknown(OTHER, 7));
    let (state, scan) = opened(dir.path(), vec![folder.clone(), other.clone()]);
    let calls = Arc::new(AtomicU32::new(0));
    let (in_edit, counted) = (Arc::clone(&state), Arc::clone(&calls));
    let (id, ticked) = (folder.id.clone(), other.id.clone());
    let seen = edit(&state, scan, move |report, selection| {
        if counted.fetch_add(1, Ordering::Relaxed) == 0 {
            let tick = |_: &ScanReport, selected: &mut BTreeSet<FindingId>| {
                selected.insert(ticked.clone());
            };
            in_edit.change_selection(tick).unwrap();
        }
        report.app_version.push('!');
        selection.insert(id.clone());
        selection.len()
    });
    assert_eq!(seen, Ok(2), "the second time it knew about the tick");
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    let both = BTreeSet::from([folder.id, other.id]);
    assert_eq!(*state.selection.read().unwrap(), both);
    assert_eq!(state.report().unwrap().app_version, "1.0.0!");
}

#[test]
fn a_change_does_not_get_into_another_report() {
    let dir = tempfile::tempdir().unwrap();
    let (state, scan) = opened(dir.path(), vec![unknown(FOLDER, 5)]);
    let another = report(vec![unknown(OTHER, 7)]);
    let (in_edit, opened) = (Arc::clone(&state), another.clone());
    let result = edit(&state, scan, move |report, _| {
        in_edit.open_report(opened.clone(), BTreeSet::new());
        report.findings.clear();
    });
    assert_eq!(result, Err(EditError::NotOpen));
    assert_eq!(*state.report().unwrap(), another);
    assert_eq!(saved(&state, scan), None);
    assert_eq!(edit(&state, scan, |_, _| ()), Err(EditError::NotOpen));
}

#[test]
fn a_cancelled_or_crashed_change_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (state, scan) = opened(dir.path(), vec![unknown(FOLDER, 5)]);
    let before = state.report().unwrap();
    let cancel = CancellationToken::new();
    let in_edit = cancel.clone();
    let cancelled = state.edit_report(scan, &cancel, move |report, _| {
        in_edit.cancel();
        report.findings.clear();
    });
    assert_eq!(block_on(cancelled), Err(EditError::Cancelled));
    let crashed = edit(&state, scan, |report, _| {
        report.findings.clear();
        panic!("test");
    });
    assert_eq!(crashed, Err(EditError::Crashed));
    assert!(Arc::ptr_eq(&before, &state.report().unwrap()));
    assert_eq!(saved(&state, scan), None);
}

#[test]
fn the_same_report_is_not_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let (state, scan) = opened(dir.path(), vec![unknown(FOLDER, 5)]);
    let before = state.report().unwrap();
    assert_eq!(edit(&state, scan, |_, _| ()), Ok(()));
    assert!(Arc::ptr_eq(&before, &state.report().unwrap()));
    assert_eq!(saved(&state, scan), None);
}

#[test]
fn a_change_that_was_not_written_stays_and_is_told_about() {
    let dir = tempfile::tempdir().unwrap();
    let (state, scan) = opened(dir.path(), vec![unknown(FOLDER, 5)]);
    // A folder where the file should be.
    let file = state.data_dir.as_ref().unwrap().scans();
    let file = file.join(format!("{scan}.json"));
    std::fs::create_dir_all(file.join("in the way")).unwrap();
    let rename = |name: &'static str| {
        edit(&state, scan, move |report, _| {
            name.clone_into(&mut report.app_version);
        })
    };
    for name in ["first", "second"] {
        assert_eq!(rename(name), Ok(()));
        let open = state.report().unwrap();
        assert_eq!(open.app_version, name);
        let keys: Vec<_> = open
            .issues
            .iter()
            .map(|issue| &*issue.message_key)
            .collect();
        assert_eq!(keys, [SAVE_FAILED], "once");
    }
    // The next one gets into the file and takes the message away.
    std::fs::rename(&file, dir.path().join("moved")).unwrap();
    assert_eq!(rename("third"), Ok(()));
    let open = state.report().unwrap();
    assert_eq!(open.issues, []);
    assert_eq!(saved(&state, scan).as_ref(), Some(&*open));
}

#[test]
fn a_finding_goes_away_with_everything_in_it() {
    let mut folder = unknown(FOLDER, 5);
    let mut inside = unknown(r"{HOME}\Folder\In", 3);
    let deep = unknown(r"{HOME}\Folder\In\Deep", 1);
    let mut outer = sized(r"{HOME}", Category::UserFiles, 100);
    let mut other = unknown(OTHER, 7);
    other.default_selected = true;
    outer.children = vec![folder.id.clone(), other.id.clone()];
    folder.children = vec![inside.id.clone()];
    // A circle must not hang.
    inside.children = vec![deep.id.clone(), folder.id.clone()];
    let id = folder.id.clone();
    let mut selection: BTreeSet<_> = [&deep, &other].map(|finding| finding.id.clone()).into();
    let mut report = report(vec![outer, folder, inside, deep, other.clone()]);
    report.unknown_summaries = vec![summary(OTHER), summary(FOLDER)];

    remove_finding(&mut report, &mut selection, &id);
    let left: Vec<_> = report.findings.iter().map(|found| &*found.title).collect();
    assert_eq!(left, [r"{HOME}", OTHER]);
    assert_eq!(report.findings[0].children, [other.id.clone()]);
    assert_eq!(report.unknown_summaries, [summary(OTHER)]);
    assert_eq!(selection, BTreeSet::from([other.id]));
    assert_eq!(report.totals.unknown_count, 1);
    assert_eq!(report.totals.all.count, 2);
}
