//! A real pipeline that sees only a folder of the test.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use serde_json::{json, Value};
use sk_core::model::{Category, FindingId, ScanReport, Target};
use sk_core::registry::MemRegistry;
use tauri::async_runtime::block_on;

use super::*;
use crate::jobs::test_page::{Page, Received};
use crate::selection::recommended;
use crate::test_report::{finding, report};
use crate::test_state::state;

const OLD: &str = r"{HOME}\Old";

/// A program with an open report, and the profile of a fake user.
struct Folders {
    page: Page,
    dir: tempfile::TempDir,
}

impl Folders {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let page = Page::new(state(dir.path()));
        let folders = Self { page, dir };
        std::fs::create_dir_all(folders.scans()).unwrap();
        folders.open(report(vec![finding(OLD, Category::UserFiles)]));
        folders
    }

    fn open(&self, report: ScanReport) {
        let selection = recommended(&report);
        self.page.state().open_report(report, selection);
    }

    fn scans(&self) -> PathBuf {
        self.page.state().data_dir.as_ref().unwrap().scans()
    }

    fn env(&self) -> Arc<Environment> {
        block_on(self.page.state().env()).unwrap()
    }

    /// A folder with one file in the profile.
    fn folder(&self, name: &str) -> PathBuf {
        let home = self
            .env()
            .known_folder(KnownFolder::Home)
            .unwrap()
            .join(name);
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("notes.txt"), "twelve bytes").unwrap();
        home
    }

    fn start(&self, folder: &Path) -> Result<JobId, CmdError> {
        self.start_after(folder, |_| {})
    }

    /// The measuring begins after `before`.
    fn start_after(
        &self,
        folder: &Path,
        before: impl FnOnce(&mut Environment) + Send + 'static,
    ) -> Result<JobId, CmdError> {
        let folder = folder.to_string_lossy();
        let quiet = |pipeline: ScanPipeline| {
            pipeline
                .with_rules_registry(Arc::new(MemRegistry::new()))
                .with_network(false)
        };
        block_on(start_with(self.page.handle(), &folder, quiet, before))
    }

    /// Starts a job that waits until something is sent or the sender is gone.
    fn start_waiting(&self, folder: &Path) -> (JobId, Sender<()>) {
        let (go, wait): (Sender<()>, Receiver<()>) = channel();
        let job = self
            .start_after(folder, move |_| {
                let _ = wait.recv();
            })
            .unwrap();
        (job, go)
    }

    fn code(&self, folder: &Path) -> String {
        self.start(folder).unwrap_err().code
    }

    fn report(&self) -> Arc<ScanReport> {
        self.page.state().report().unwrap()
    }

    fn selection(&self) -> BTreeSet<FindingId> {
        let state = self.page.state();
        let selection = state.selection.read().unwrap();
        selection.clone()
    }

    /// The only event of a job that has added nothing.
    fn ended(&self, job: JobId) -> Value {
        let events: Vec<Received> = self.page.until_end(job);
        let names: Vec<_> = events.iter().map(|event| event.0).collect();
        assert_eq!(names, ["sk://job-finished"]);
        events[0].1.clone()
    }
}

#[test]
fn a_folder_gets_into_the_open_report() {
    let folders = Folders::new();
    let folder = folders.folder("Projects");
    let job = folders.start(&folder).unwrap();
    let events = folders.page.until_end(job);
    let report = folders.report();
    let added = report
        .findings
        .iter()
        .find(|finding| {
            matches!(&finding.target, Target::FileSet { resolved, .. } if *resolved == folder)
        })
        .unwrap();
    assert!(added.default_selected);
    assert_eq!(added.stats.as_ref().unwrap().total_bytes, 12);
    let outcome = json!({ "kind": "added", "id": added.id, "also_selected": 0 });
    assert_eq!(
        events,
        [
            (
                "sk://user-finding",
                json!({ "job": job, "outcome": outcome })
            ),
            (
                "sk://job-finished",
                json!({ "job": job, "kind": "add_folder", "outcome": "ok", "error": null })
            ),
        ]
    );
    assert_eq!(folders.selection(), BTreeSet::from([added.id.clone()]));
    let file = folders.scans().join(format!("{}.json", report.scan_id));
    let saved: ScanReport = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(saved, *report);

    // The same folder again: only the selection could change.
    folders.page.state().selection.write().unwrap().clear();
    let job = folders.start(&folder).unwrap();
    let events = folders.page.until_end(job);
    let listed = json!({ "kind": "already_listed", "id": added.id });
    assert_eq!(events[0].1["outcome"], listed);
    assert!(Arc::ptr_eq(&report, &folders.report()));
    assert_eq!(folders.selection(), BTreeSet::from([added.id.clone()]));

    // A folder inside it.
    let inside = folders.folder("Projects/Inside");
    let job = folders.start(&inside).unwrap();
    let events = folders.page.until_end(job);
    let included = json!({ "kind": "already_included", "parent": added.id });
    assert_eq!(events[0].1["outcome"], included);
    assert!(Arc::ptr_eq(&report, &folders.report()));
}

#[test]
fn folders_of_the_system_and_of_the_program_are_refused() {
    let folders = Folders::new();
    let env = folders.env();
    let windows = env.known_folder(KnownFolder::WinDir).unwrap();
    // The fake computer is in a folder, as the real one is on a drive.
    let drive = windows.parent().unwrap();
    let data = folders.dir.path().join("savekeeper-data");
    for folder in [
        windows,
        &windows.join("Temp"),
        drive,
        &data,
        &data.join("logs"),
    ] {
        assert_eq!(folders.code(folder), "folder_not_allowed", "{folder:?}");
    }
    assert_eq!(folders.code(Path::new("")), "empty_value");
    assert_eq!(folders.code(Path::new("Projects")), "folder_unreadable");
}

#[cfg(windows)]
#[test]
fn the_root_of_the_system_drive_is_refused_and_others_are_not() {
    let mut env = Environment::fake(Path::new(r"C:\"));
    let windows = PathBuf::from(r"C:\Windows");
    env.known_folders.insert(KnownFolder::WinDir, windows);
    let allowed = |folder: &str| is_allowed(Path::new(folder), &env, Path::new(r"D:\App\data"));
    for (folder, expected) in [
        (r"C:\", false),
        (r"c:\windows\System32", false),
        (r"D:\app\Data", false),
        (r"D:\", true),
        (r"C:\WindowsApps", true),
        (r"D:\App", true),
    ] {
        assert_eq!(allowed(folder), expected, "{folder}");
    }
}

#[test]
fn there_is_nothing_to_add_to_without_a_report() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let error = block_on(start(page.handle(), "Projects")).unwrap_err();
    assert_eq!(error, CmdError::new("no_report"));
}

#[test]
fn a_folder_that_is_gone_is_told_about_at_the_end() {
    let folders = Folders::new();
    let gone = folders.folder("Projects").join("gone");
    let before = folders.report();
    let job = folders.start(&gone).unwrap();
    let end = folders.ended(job);
    assert_eq!(end["outcome"], "error");
    assert_eq!(end["error"]["code"], "folder_unreadable");
    assert_eq!(
        end["error"]["journal_id"],
        Value::Null,
        "not in the Journal"
    );
    assert!(Arc::ptr_eq(&before, &folders.report()));
}

#[test]
fn a_cancelled_measuring_changes_nothing() {
    let folders = Folders::new();
    let folder = folders.folder("Projects");
    let before = folders.report();
    let (job, go) = folders.start_waiting(&folder);
    assert_eq!(folders.code(&folder), "busy");
    let scan = JobSpec {
        kind: JobKind::Scan,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let scan = crate::jobs::start(folders.page.handle(), scan, |_| async { Ok(()) });
    assert_eq!(scan, Err(CmdError::new("busy")));

    folders.page.state().jobs.cancel(job);
    assert_eq!(folders.ended(job)["outcome"], "cancelled");
    drop(go);
    assert!(Arc::ptr_eq(&before, &folders.report()));
    assert_eq!(folders.selection(), BTreeSet::new());
}

#[test]
fn a_folder_does_not_get_into_a_report_opened_meanwhile() {
    let folders = Folders::new();
    let folder = folders.folder("Projects");
    let (job, go) = folders.start_waiting(&folder);
    let another = report(vec![]);
    folders.open(another.clone());
    drop(go);
    assert_eq!(folders.ended(job)["outcome"], "cancelled");
    assert_eq!(*folders.report(), another);
    assert_eq!(folders.selection(), BTreeSet::new());
}

#[test]
fn what_the_user_selects_during_the_measuring_stays_selected() {
    let folders = Folders::new();
    let folder = folders.folder("Projects");
    let (job, go) = folders.start_waiting(&folder);
    let old = folders.report().findings[0].id.clone();
    let state = folders.page.state();
    let tick = |_: &ScanReport, selection: &mut BTreeSet<FindingId>| {
        selection.insert(old.clone());
    };
    state.change_selection(tick).unwrap();
    drop(go);
    let events = folders.page.until_end(job);
    let added = events[0].1["outcome"]["id"].as_str().unwrap().to_owned();
    let selection = folders.selection();
    assert_eq!(selection.len(), 2);
    assert!(selection.contains(&old));
    assert!(selection.iter().any(|id| id.as_str() == added));
}
