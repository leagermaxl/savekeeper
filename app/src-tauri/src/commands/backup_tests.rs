//! Only temporary folders and a fake computer.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use sk_backup::{EstimateBlocker, EstimateWarning};
use sk_core::model::{AppKind, AppRef, Category, Finding, FindingId, ScanReport, Target};
use tauri::async_runtime::block_on;

use super::*;
use crate::commands::system::{open_path, OpenTarget};
use crate::explorer::Place;
use crate::jobs::test_page::Page;
use crate::jobs::{self, JobError, JobKind, JobSpec};
use crate::selection::SelectionTotals;
use crate::test_report::{report, sized};
use crate::test_state::{state, state_with};

const PLAIN: BackupOptionsDto = BackupOptionsDto {
    format: BackupFormat::Zip,
    encrypt: false,
    huge_file_confirmed: false,
};
const ENCRYPTED: BackupOptionsDto = BackupOptionsDto {
    encrypt: true,
    ..PLAIN
};

/// A page with an open report; everything in it is selected.
fn page(state: AppState, report: ScanReport) -> Page {
    let selection = report.findings.iter().map(|f| f.id.clone()).collect();
    state.open_report(report, selection);
    Page::new(state)
}

fn keys() -> Finding {
    let mut keys = sized(r"{HOME}\.ssh", Category::Credentials, 1000);
    if let Target::FileSet { resolved, .. } = &mut keys.target {
        // Nothing is there; an empty path would count as a parent of every target.
        *resolved = PathBuf::from(r"Z:\nowhere\.ssh");
    }
    keys
}

/// An estimate for `folder`.
fn ask(page: &Page, folder: &Path, options: BackupOptionsDto) -> Result<BackupEstimate, CmdError> {
    let target = BackupTargetDto {
        parent_dir: folder.to_str().unwrap().to_owned(),
        name: "backup".to_owned(),
    };
    block_on(estimate_backup(page.state(), target, options))
}

fn stale(estimate: &BackupEstimate) -> Vec<&Path> {
    let paths = estimate
        .warnings
        .iter()
        .filter_map(|warning| match warning {
            EstimateWarning::StalePartial { path, .. } => Some(path.as_path()),
            _ => None,
        });
    paths.collect()
}

fn delete(page: &Page, path: &Path) -> Result<(), String> {
    let path = path.to_str().unwrap().to_owned();
    block_on(delete_stale_partial(page.state(), path)).map_err(|error| error.code)
}

fn unknown() -> Result<(), String> {
    Err("unknown_partial".to_owned())
}

/// What an interrupted backup leaves.
fn interrupted(folder: &Path, name: &str) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    let path = folder.join(name);
    fs::write(&path, "half").unwrap();
    path
}

#[test]
fn the_estimate_counts_the_selection_and_leaves_no_trace() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    fs::create_dir(&target).unwrap();
    let page = page(state(dir.path()), report(vec![keys()]));

    let estimate = ask(&page, &target, PLAIN).unwrap();
    let totals = (page.state()).with_selection(|r, s| SelectionTotals::of(r, s));
    assert_eq!(estimate.total_bytes, totals.unwrap().selected_bytes);
    assert_eq!(estimate.blockers, []);
    let sensitive = EstimateWarning::Sensitive { count: 1 };
    assert!(estimate.warnings.contains(&sensitive));
    assert_eq!(fs::read_dir(&target).unwrap().count(), 0);

    let size = |options| block_on(estimate_size(page.state(), options)).unwrap();
    assert_eq!(size(PLAIN).total_bytes, 1000);
    let archive = estimate.estimated_archive_bytes;
    assert_eq!(size(PLAIN).estimated_archive_bytes, archive);
    assert_eq!(
        size(ENCRYPTED).required_bytes,
        2 * size(PLAIN).required_bytes
    );
}

/// The switch of the screen counts, not the config it was filled in from.
#[test]
fn the_options_win_over_the_config() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::default();
    config.backup.format = BackupFormat::Dir;
    config.backup.encrypt = true;
    let page = page(state_with(dir.path(), config), report(vec![keys()]));
    let sensitive = EstimateWarning::Sensitive { count: 1 };

    let plain = ask(&page, dir.path(), PLAIN).unwrap();
    assert_eq!(plain.blockers, []);
    assert!(plain.warnings.contains(&sensitive));
    let encrypted = ask(&page, dir.path(), ENCRYPTED).unwrap();
    assert_eq!(encrypted.blockers, []);
    assert!(!encrypted.warnings.contains(&sensitive));
}

#[test]
fn folders_that_cannot_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let mut inside = keys();
    if let Target::FileSet { resolved, .. } = &mut inside.target {
        *resolved = dir.path().to_owned();
    }
    let id = inside.id.clone();
    let page = page(state(dir.path()), report(vec![inside]));
    let blockers = |folder: &Path| ask(&page, folder, PLAIN).unwrap().blockers;
    assert_eq!(
        blockers(dir.path()),
        [EstimateBlocker::TargetInsideSource { finding: id }]
    );
    assert!(blockers(&dir.path().join("gone")).contains(&EstimateBlocker::NotWritable));
    for relative in ["", "backups", r"..\backups"] {
        let error = ask(&page, Path::new(relative), PLAIN).unwrap_err();
        assert_eq!(error, CmdError::new("folder_unreadable"));
    }
}

#[test]
fn exclusions_that_are_not_those_of_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    let mut scan = report(vec![keys()]);
    scan.options.exclude_digest = Some("another".to_owned());
    let page = page(state(dir.path()), scan);
    let warnings = ask(&page, dir.path(), PLAIN).unwrap().warnings;
    assert_eq!(warnings.last(), Some(&EstimateWarning::ExclusionsChanged));
}

#[test]
fn an_unfinished_backup_is_shown_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = interrupted(dir.path(), "old.zip.partial");
    let shown = Arc::new(Mutex::new(Vec::new()));
    let explorer = Arc::clone(&shown);
    let state = AppState {
        explorer: Arc::new(move |_, place| {
            explorer.lock().unwrap().push(place.clone());
            Ok(())
        }),
        ..state(dir.path())
    };
    let page = page(state, report(vec![keys()]));
    let open = || {
        let path = path.to_str().unwrap().to_owned();
        block_on(open_path(page.state(), OpenTarget::StalePartial { path }))
    };
    // Nobody has asked for this folder yet.
    assert_eq!(open().unwrap_err().code, "unknown_partial");
    assert_eq!(delete(&page, &path), unknown());
    assert!(path.exists());

    assert_eq!(stale(&ask(&page, dir.path(), PLAIN).unwrap()), [&path]);
    assert_eq!(open(), Ok(()));
    assert_eq!(*shown.lock().unwrap(), [Place::File(path.clone())]);
    assert_eq!(delete(&page, &path), Ok(()));
    assert!(!path.exists());
    assert_eq!(delete(&page, &path), unknown());
}

/// Whatever the page sends, only what the last estimate has found is touched.
#[test]
fn foreign_paths_are_not_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (one, two) = (dir.path().join("one"), dir.path().join("two"));
    let first = interrupted(&one, "a.zip.partial");
    let second = interrupted(&two, "b.zip.partial");
    let document = interrupted(&one, "diploma.docx");
    let foreign = one.join("foreign.partial");
    interrupted(&foreign, "photo.jpg");
    let page = page(state(dir.path()), report(vec![keys()]));

    assert_eq!(stale(&ask(&page, &one, PLAIN).unwrap()), [&first]);
    for path in [
        &document,
        &foreign,
        &one,
        &second,
        &one.join(".").join("..").join("one").join("a.zip.partial"),
    ] {
        assert_eq!(delete(&page, path), unknown(), "{}", path.display());
    }
    // Another folder is on the screen now.
    assert_eq!(stale(&ask(&page, &two, PLAIN).unwrap()), [&second]);
    assert_eq!(delete(&page, &first), unknown());
    // And after an estimate that has failed there is nothing.
    ask(&page, Path::new("relative"), PLAIN).unwrap_err();
    assert_eq!(delete(&page, &second), unknown());
    for path in [&first, &second, &document, &foreign.join("photo.jpg")] {
        assert!(path.exists(), "{}", path.display());
    }
}

/// Since the estimate the user has put a file of their own into the folder.
#[test]
fn a_folder_that_is_no_longer_only_ours_stays() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("old.partial");
    interrupted(&folder, "entries.jsonl");
    let page = page(state(dir.path()), report(vec![keys()]));
    assert_eq!(stale(&ask(&page, dir.path(), PLAIN).unwrap()), [&folder]);
    let own = interrupted(&folder, "photo.jpg");
    assert_eq!(delete(&page, &folder), unknown());
    assert!(own.exists() && folder.join("entries.jsonl").exists());
}

#[test]
fn nothing_is_deleted_during_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    let path = interrupted(dir.path(), "old.zip.partial");
    let page = page(state(dir.path()), report(vec![keys()]));
    ask(&page, dir.path(), PLAIN).unwrap();
    let spec = JobSpec {
        kind: JobKind::Backup,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let job = jobs::start(page.handle(), spec, |job| async move {
        job.cancel.cancelled().await;
        Err(JobError::Cancelled)
    })
    .unwrap();
    assert_eq!(delete(&page, &path), Err("busy".to_owned()));
    assert!(path.exists());

    page.state().jobs.cancel(job);
    page.until_end(job);
    assert_eq!(delete(&page, &path), Ok(()));
}

#[test]
fn running_programs_with_selected_data() {
    let dir = tempfile::tempdir().unwrap();
    let of = |folder: &str, name: &str, processes: &[&str]| Finding {
        app: Some(AppRef {
            id: name.to_lowercase(),
            name: name.to_owned(),
            kind: AppKind::Application,
            source_ids: BTreeMap::new(),
            installed: None,
            process_names: processes.iter().map(|&name| name.to_owned()).collect(),
        }),
        ..sized(&format!(r"{{HOME}}\{folder}"), Category::AppConfig, 1)
    };
    let findings = vec![
        of("1", "OBS Studio", &["obs64.exe", "obs32.exe"]),
        of("2", "Google Chrome", &["chrome.exe"]),
        of("3", "Google Chrome", &["chrome.exe"]),
        of("4", "Discord", &["discord.exe"]),
        of("5", "A game", &[]),
        of("6", "Code", &["code.exe"]),
        keys(),
    ];
    let not_selected = findings[5].id.clone();
    let state = AppState {
        running_processes: || {
            ["chrome.exe", "code.exe", "explorer.exe", "obs64.exe"]
                .map(str::to_owned)
                .into()
        },
        ..state(dir.path())
    };
    let page = page(state, report(findings));
    let deselect = |_: &ScanReport, selection: &mut BTreeSet<FindingId>| {
        selection.remove(&not_selected);
    };
    page.state().change_selection(deselect).unwrap();
    let app = |name: &str, findings| RunningAppDto {
        name: name.to_owned(),
        findings,
    };
    assert_eq!(
        block_on(get_running_apps(page.state())),
        Ok(vec![app("Google Chrome", 2), app("OBS Studio", 1)])
    );
}

#[test]
fn without_a_report_there_is_nothing_to_estimate() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let error = CmdError::new("no_report");
    assert_eq!(ask(&page, dir.path(), PLAIN), Err(error.clone()));
    assert_eq!(
        block_on(estimate_size(page.state(), PLAIN)),
        Err(error.clone())
    );
    assert_eq!(block_on(get_running_apps(page.state())), Err(error));
}

#[test]
fn the_name_has_the_computer_and_the_time() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let machine = block_on(page.state().env()).unwrap().machine_name.clone();
    let name = block_on(default_backup_name(page.state())).unwrap();
    let time = name.strip_prefix(&format!("SaveKeeper-{machine}-"));
    assert_eq!(time.unwrap().len(), "20260928-1430".len());
}
