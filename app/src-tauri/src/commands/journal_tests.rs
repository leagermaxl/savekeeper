//! The Journal over the life of scans, with commands that fail.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sk_core::env::Environment;
use sk_core::events::Event;
use sk_core::model::{IssueSeverity, ScanIssue, ScanReport};
use sk_engine::ScanOptions;
use tauri::async_runtime::block_on;
use tauri::Listener;
use tokio::sync::{OnceCell, Semaphore};

use super::*;
use crate::commands::scan::{get_report, load_scan};
use crate::jobs::test_page::Page;
use crate::jobs::{self, JobError, JobId, JobKind, JobSpec};
use crate::progress::ScanProgress;
use crate::test_report::report;

fn page() -> Page {
    let env = Environment::fake(Path::new("/pc"));
    Page::new(AppState {
        env: OnceCell::new_with(Some(Arc::new(env))),
        ..AppState::new(Err(CmdError::new("no_data_dir")), None)
    })
}

fn journal(page: &Page) -> Value {
    serde_json::to_value(block_on(get_journal(page.state())).unwrap()).unwrap()
}

fn ids(journal: &Value) -> Vec<&str> {
    let records = journal["records"].as_array().unwrap();
    records
        .iter()
        .map(|it| it["id"].as_str().unwrap())
        .collect()
}

fn issue(key: &str) -> ScanIssue {
    ScanIssue {
        severity: IssueSeverity::Warning,
        source: "heuristics".to_owned(),
        path: None,
        message_key: key.to_owned(),
        message_args: [].into(),
    }
}

fn report_with(key: &str) -> ScanReport {
    ScanReport {
        issues: vec![issue(key)],
        ..report(vec![])
    }
}

/// A scan that reports `key` and then waits for `end`.
fn scan(page: &Page, key: &str, end: Result<ScanReport, JobError>) -> (JobId, Arc<Semaphore>) {
    let spec = JobSpec {
        kind: JobKind::Scan,
        progress: Some(ScanProgress::new(&ScanOptions::default(), Instant::now())),
        crashed: CmdError::new("scan_internal"),
    };
    let gate = Arc::new(Semaphore::new(0));
    let open = Arc::clone(&gate);
    let event = Event::Issue { issue: issue(key) };
    let app = page.handle().clone();
    let job = jobs::start(page.handle(), spec, |job| async move {
        use tauri::Manager;

        job.events.send(event).unwrap();
        gate.acquire().await.unwrap().forget();
        let report = end?;
        app.state::<AppState>().open_report(report, BTreeSet::new());
        Ok(())
    })
    .unwrap();
    // The bridge has given it to the Journal before the page.
    page.until(|(_, payload)| payload["event"]["type"] == "issue");
    (job, open)
}

#[test]
fn the_messages_belong_to_the_scan_that_is_shown() {
    let page = page();
    let empty = json!({
        "scan": { "kind": "none" },
        "scan_attention": 0,
        "backup_attention": 0,
        "records": [],
    });
    assert_eq!(journal(&page), empty);

    let ready = report_with("report.save_failed");
    let id = ready.scan_id;
    let (job, open) = scan(&page, "heuristic.access_denied", Ok(ready));
    let now = journal(&page);
    assert_eq!(now["scan"], json!({ "kind": "running", "job": job }));
    assert_eq!(ids(&now), ["scan:folders_unread"]);
    assert_eq!(now["scan_attention"], 1);
    open.add_permits(1);
    page.until_end(job);
    let shown = journal(&page);
    let scan_of = |reopened: bool| {
        json!({
            "kind": "report",
            "scan_id": id,
            "finished_at": "1970-01-01T00:00:00Z",
            "findings": 0,
            "reopened": reopened,
        })
    };
    assert_eq!(shown["scan"], scan_of(false));
    assert_eq!(ids(&shown), ["scan:report_not_kept"]);

    // A stopped scan leaves nothing.
    let (job, open) = scan(&page, "collector.failed", Err(JobError::Cancelled));
    assert_eq!(ids(&journal(&page)), ["scan:search_failed"]);
    open.add_permits(1);
    page.until_end(job);
    assert_eq!(journal(&page), shown);

    // A failed one stays until the report is opened again.
    let error = CmdError::new("scan_internal");
    let end = Err(JobError::Failed(error.clone()));
    let (job, open) = scan(&page, "llm.unreachable", end);
    open.add_permits(1);
    let events = page.until_end(job);
    assert_eq!(events.last().unwrap().1["error"], json!(error));
    let now = journal(&page);
    assert_eq!(now["scan"], json!({ "kind": "failed", "error": error }));
    assert_eq!(ids(&now), ["scan:ai_incomplete"]);
    block_on(load_scan(page.state(), id)).unwrap();
    assert_eq!(journal(&page), shown);

    // The next scan starts without the messages of the previous one.
    let (job, open) = scan(&page, "new.key", Err(JobError::Cancelled));
    assert_eq!(ids(&journal(&page)), ["scan:new.key"]);
    open.add_permits(1);
    page.until_end(job);
}

#[test]
fn a_saved_scan_is_marked() {
    let page = page();
    let state = page.state();
    let before = state.before_reading().unwrap();
    let saved = report_with("collector.failed");
    state.open_saved(saved, BTreeSet::new(), &before).unwrap();
    let now = journal(&page);
    assert_eq!(now["scan"]["reopened"], true);
    assert_eq!(ids(&now), ["scan:search_failed"]);
    state.open_report(report(vec![]), BTreeSet::new());
    assert_eq!(journal(&page)["scan"]["reopened"], false);
}

#[test]
fn a_failed_command_is_recorded_and_a_refusal_is_not() {
    let page = page();
    let error = block_on(get_report(page.state(), None)).unwrap_err();
    assert_eq!((&*error.code, &error.journal_id), ("no_report", &None));
    assert!(ids(&journal(&page)).is_empty());

    let error = block_on(get_report(page.state(), Some(JobId::nil()))).unwrap_err();
    assert_eq!(error.code, "unknown_scan");
    let now = journal(&page);
    assert_eq!(ids(&now), [error.journal_id.unwrap()]);
    let record = &now["records"][0];
    assert_eq!(
        (&record["kind"], &record["section"]),
        (&json!("action_failed"), &json!("know"))
    );
    assert_eq!(now["scan"], json!({ "kind": "none" }));
    assert_eq!(now["scan_attention"], 0, "not a message of the scan");
}

/// The page subscribes first and asks after every event, so nothing is lost if every change
/// is followed by one.
#[test]
fn the_page_learns_about_every_change() {
    let page = page();
    let (tx, changes) = channel();
    page.handle()
        .listen_any("sk://journal-changed", move |event| {
            let _ = tx.send(serde_json::from_str::<Value>(event.payload()).unwrap());
        });
    crate::journal::announce(page.handle());
    let until = |scan: u32| {
        let wanted = json!({ "scan_attention": scan, "backup_attention": 0 });
        // Several changes may be told at once, the last one is always told.
        while changes.recv_timeout(Duration::from_secs(60)).unwrap() != wanted {}
    };
    let state = page.state();
    state.open_report(report_with("collector.failed"), BTreeSet::new());
    until(1);
    state.open_report(report(vec![]), BTreeSet::new());
    until(0);
    let (job, open) = scan(&page, "collector.failed", Err(JobError::Cancelled));
    until(1);
    open.add_permits(1);
    page.until_end(job);
    until(0);
    let failed = JobError::Failed(CmdError::new("scan_internal"));
    let (job, open) = scan(&page, "collector.failed", Err(failed));
    until(1);
    open.add_permits(1);
    page.until_end(job);
    state.forget_failed_scan();
    until(0);
}

/// Every command that can fail tells the Journal (SPEC-11 §4.1). A command that only returns
/// `Ok` needs nothing; the Journal itself would never stop.
#[test]
fn every_command_goes_through_the_wrapper() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.to_string_lossy().ends_with("_tests.rs") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        for command in source.split("#[tauri::command]").skip(1) {
            seen += 1;
            // Up to the end of the function.
            let (command, _) = command.split_once("\n}\n").unwrap();
            let (head, body) = command.split_once("Result<").unwrap();
            let name = head.split("fn ").nth(1).unwrap();
            let name = name.split(['(', '<']).next().unwrap();
            let infallible = !body.contains('?') && body.contains("\n    Ok(");
            assert!(
                body.contains(".command(") || infallible || name == "get_journal",
                "`{name}` does not use `AppState::command`"
            );
        }
    }
    assert!(seen > 10, "{seen}");
}
