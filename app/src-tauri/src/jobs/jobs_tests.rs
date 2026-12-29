//! Tests of [`super`] and of the bridge, with work made up here.

use std::sync::{Arc, Barrier};
use std::time::Duration;

use serde_json::{json, Value};
use sk_core::events::ScanPhase;
use sk_core::model::{IssueSeverity, ScanIssue};
use sk_engine::ScanOptions;
use tauri::test::MockRuntime;
use tauri::AppHandle;
use tokio::sync::Semaphore;

use super::cloud::tests::question;
use super::test_page::{Page, Received};
use super::*;
use crate::progress::ScanRunState;
use crate::state::AppState;

const KINDS: [JobKind; 4] = [
    JobKind::Scan,
    JobKind::Backup,
    JobKind::AddFolder,
    JobKind::Manifest,
];

fn page() -> Page {
    Page::new(AppState::new(Err(CmdError::new("no_data_dir")), None))
}

fn spec(kind: JobKind) -> JobSpec {
    JobSpec {
        kind,
        progress: (kind == JobKind::Scan)
            .then(|| ScanProgress::new(&ScanOptions::default(), Instant::now())),
        crashed: CmdError::new("scan_internal"),
    }
}

/// A job that runs until it is cancelled.
fn endless(app: &AppHandle<MockRuntime>, kind: JobKind) -> Result<JobId, CmdError> {
    start(app, spec(kind), |job| async move {
        job.cancel.cancelled().await;
        Err(JobError::Cancelled)
    })
}

fn finished(job: JobId, kind: &str, outcome: &str, error: Value) -> Received {
    (
        "sk://job-finished",
        json!({ "job": job, "kind": kind, "outcome": outcome, "error": error }),
    )
}

fn measured(done: u64) -> Event {
    Event::Progress {
        phase: ScanPhase::Measure,
        done,
        total: Some(1000),
        current: Some(format!(r"{{HOME}}\{done}")),
    }
}

/// SPEC-11 §4.1: which job is refused while another one is running.
#[test]
fn busy() {
    use JobKind::{AddFolder, Backup, Manifest, Scan};
    for (running, refused) in [
        (Scan, vec![Scan, AddFolder, Manifest]),
        (Backup, vec![Backup, AddFolder]),
        (AddFolder, vec![Scan, Backup, AddFolder]),
        (Manifest, vec![Manifest]),
    ] {
        for new in KINDS {
            let jobs = Jobs::default();
            jobs.begin(running, None).unwrap();
            let answer = jobs.begin(new, None).map(|_| ());
            let expected = if refused.contains(&new) {
                Err(CmdError::new("busy"))
            } else {
                Ok(())
            };
            assert_eq!(answer, expected, "{new:?} during {running:?}");
        }
    }
}

/// Unfinished backups are deleted without the lock: a new one must not start meanwhile.
#[test]
fn a_deletion_and_a_backup_exclude_each_other() {
    let jobs = Jobs::default();
    let busy = CmdError::new("busy");
    let (one, two) = (
        jobs.begin_deletion().unwrap(),
        jobs.begin_deletion().unwrap(),
    );
    drop(one);
    let answer = jobs.begin(JobKind::Backup, None).map(|_| ());
    assert_eq!(answer, Err(busy.clone()));
    assert!(jobs.begin(JobKind::Scan, None).is_ok());
    drop(two);
    let backup = jobs.begin(JobKind::Backup, None).unwrap().id;
    assert_eq!(jobs.begin_deletion().map(|_| ()), Err(busy));
    jobs.end(backup, None, Instant::now());
    assert!(jobs.begin_deletion().is_ok());
}

#[test]
fn an_ended_job_blocks_nobody() {
    for kind in KINDS {
        for error in [None, Some(CmdError::new("scan_internal"))] {
            let jobs = Jobs::default();
            let id = jobs.begin(kind, None).unwrap().id;
            jobs.end(id, error.as_ref(), Instant::now());
            for new in KINDS {
                let begun = jobs.begin(new, None).unwrap();
                jobs.end(begun.id, None, Instant::now());
            }
        }
    }
}

#[test]
fn of_two_simultaneous_starts_one_is_refused() {
    let page = page();
    let app = page.handle();
    let barrier = Barrier::new(2);
    let answers = std::thread::scope(|scope| {
        let threads = [(); 2].map(|()| {
            scope.spawn(|| {
                barrier.wait();
                endless(app, JobKind::Scan)
            })
        });
        threads.map(|thread| thread.join().unwrap())
    });
    let (started, refused): (Vec<_>, Vec<_>) = answers.into_iter().partition(Result::is_ok);
    assert_eq!(refused, [Err(CmdError::new("busy"))]);
    let job = *started[0].as_ref().unwrap();
    page.state().jobs.cancel(job);
    page.until_end(job);
}

/// Everything the job reported comes in its order, then the end, then nothing: neither from
/// the job itself nor from a thread that did not notice the end.
#[test]
fn events_come_before_the_end_and_never_after() {
    let page = page();
    let (tx, rx) = std::sync::mpsc::channel();
    let job = start(page.handle(), spec(JobKind::Backup), |job| async move {
        for count in 0..200 {
            job.events.send(Event::FindingsAdded { count }).unwrap();
        }
        tx.send(job.events).unwrap();
        Ok(())
    })
    .unwrap();
    let mut events = page.until_end(job);
    assert_eq!(
        events.pop().unwrap(),
        finished(job, "backup", "ok", Value::Null)
    );
    let expected: Vec<_> = (0..200)
        .map(|count| {
            let event = json!({ "type": "findings_added", "count": count });
            ("sk://event", json!({ "job": job, "event": event }))
        })
        .collect();
    assert_eq!(events, expected);

    let late = rx.recv().unwrap();
    assert!(late.send(Event::FindingsAdded { count: 1 }).is_err());
    assert!(page.is_silent(Duration::from_millis(200)));
}

/// The page learns only the code: the text of a panic may contain anything.
#[test]
fn a_panic_ends_the_job_and_frees_its_place() {
    let page = page();
    let job = start(page.handle(), spec(JobKind::Scan), |_| async {
        panic!(r"no access to C:\Users\Secret");
    })
    .unwrap();
    let events = page.until_end(job);
    let error = json!({
        "code": "scan_internal",
        "message_key": "error.scan_internal",
        "args": {},
        "journal_id": null,
    });
    assert_eq!(
        events.last().unwrap(),
        &finished(job, "scan", "error", error.clone())
    );
    // The screen learns it from its own event, before the end.
    let (name, progress) = &events[events.len() - 2];
    assert_eq!(*name, "sk://scan-progress");
    assert_eq!(
        progress["state"],
        json!({ "kind": "failed", "error": error })
    );
    assert!(!format!("{events:?}").contains("Secret"));

    // The error waits for a page that reloads, but not for another scan.
    let jobs = &page.state().jobs;
    assert_eq!(jobs.scan_progress(Instant::now()).unwrap().job, job);
    let next = endless(page.handle(), JobKind::Scan).unwrap();
    assert_eq!(jobs.scan_progress(Instant::now()).unwrap().job, next);
    jobs.cancel(next);
    page.until_end(next);
    assert_eq!(jobs.scan_progress(Instant::now()), None);
}

/// A bug in the bridge itself: the job must not block others until the program restarts.
#[test]
fn a_panic_of_the_bridge_ends_the_job_once() {
    // The first snapshot of the scan panics, `sk://scan-progress` is unknown here.
    let api = tauri_specta::Builder::new()
        .events(tauri_specta::collect_events![crate::events::JobFinished]);
    let state = AppState::new(Err(CmdError::new("no_data_dir")), None);
    let page = Page::with_api(state, &api);
    let (tx, cancelled) = std::sync::mpsc::channel();
    let job = start(page.handle(), spec(JobKind::Scan), |job| async move {
        job.cancel.cancelled().await;
        tx.send(()).unwrap();
        Ok(())
    })
    .unwrap();
    let error = CmdError::new("scan_internal");
    assert_eq!(page.next(), finished(job, "scan", "error", json!(error)));
    assert!(page.is_silent(Duration::from_millis(200)));
    // The work does not go on without anybody listening.
    cancelled.recv_timeout(Duration::from_secs(60)).unwrap();

    let jobs = &page.state().jobs;
    assert_eq!(
        jobs.scan_progress(Instant::now()).unwrap().state,
        ScanRunState::Failed { error }
    );
    assert!(!jobs.end(job, None, Instant::now()), "already over");
    assert!(jobs.begin(JobKind::Scan, None).is_ok());
}

#[test]
fn an_open_report_replaces_the_error_of_a_scan() {
    let jobs = Jobs::default();
    let progress = || Some(ScanProgress::new(&ScanOptions::default(), Instant::now()));
    let failed = jobs.begin(JobKind::Scan, progress()).unwrap().id;
    // Not the scan that is still running.
    jobs.forget_failed_scan();
    assert!(jobs.scan_progress(Instant::now()).is_some());
    let error = CmdError::new("scan_internal");
    jobs.end(failed, Some(&error), Instant::now());
    assert!(jobs.scan_progress(Instant::now()).is_some());
    jobs.forget_failed_scan();
    assert_eq!(jobs.scan_progress(Instant::now()), None);
}

/// SPEC-11 §4.1: nothing is opened over a scan that the caller has not noticed.
#[test]
fn a_report_is_opened_only_if_no_scan_has_started() {
    let jobs = Jobs::default();
    let never = || panic!("opened over a scan");
    let before = jobs.scans().unwrap();
    jobs.begin(JobKind::Manifest, None).unwrap();
    assert_eq!(jobs.scans(), Ok(before), "not a scan");

    let scan = jobs.begin(JobKind::Scan, None).unwrap().id;
    assert_eq!(jobs.scans(), Err(CmdError::new("busy")));
    let busy = Err(CmdError::new("busy"));
    assert_eq!(jobs.open_after_scans(before, never), busy);
    // It leaves no trace of itself.
    jobs.end(scan, None, Instant::now());
    assert_eq!(jobs.open_after_scans(before, never), busy);

    let mut opened = false;
    let answer = jobs.open_after_scans(jobs.scans().unwrap(), || {
        assert!(jobs.jobs.try_lock().is_err(), "a scan could start now");
        opened = true;
    });
    assert_eq!(answer, Ok(()));
    assert!(opened);
}

#[test]
fn cancel_is_seen_at_once_and_a_late_one_changes_nothing() {
    let page = page();
    let jobs = &page.state().jobs;
    let gate = Arc::new(Semaphore::new(0));
    let open = Arc::clone(&gate);
    // Slow to stop, so that the page has something to show.
    let job = start(page.handle(), spec(JobKind::Scan), |job| async move {
        job.cancel.cancelled().await;
        let _ = gate.acquire().await;
        Err(JobError::Cancelled)
    })
    .unwrap();
    jobs.cancel(JobId::new_v4());
    jobs.cancel(job);
    page.until(|(_, payload)| payload["state"]["kind"] == "stopping");
    // The place is taken until the job has really stopped.
    assert_eq!(
        endless(page.handle(), JobKind::Scan),
        Err(CmdError::new("busy"))
    );
    jobs.cancel(job);
    open.add_permits(1);
    let events = page.until_end(job);
    assert_eq!(events, [finished(job, "scan", "cancelled", Value::Null)]);

    jobs.cancel(job);
    assert!(page.is_silent(Duration::from_millis(200)));
}

/// The user pressed «Stop» when the work was already done, or when it was failing.
#[test]
fn cancel_at_the_moment_of_the_end() {
    let failed = || JobError::Failed(CmdError::new("scan_internal"));
    let page = page();
    for (result, outcome) in [
        (Ok(()), "ok"),
        (Err(JobError::Cancelled), "cancelled"),
        (Err(failed()), "cancelled"),
    ] {
        let job = start(page.handle(), spec(JobKind::Scan), |job| async move {
            job.cancel.cancelled().await;
            result
        })
        .unwrap();
        page.state().jobs.cancel(job);
        let events = page.until_end(job);
        assert_eq!(
            *events.last().unwrap(),
            finished(job, "scan", outcome, Value::Null)
        );
        assert_eq!(page.state().jobs.scan_progress(Instant::now()), None);
    }
}

/// SPEC-11 §4.16: both write the file of the game database.
#[test]
fn a_scan_stops_the_update_of_the_game_database_and_waits_for_it() {
    let page = page();
    let gate = Arc::new(Semaphore::new(0));
    let open = Arc::clone(&gate);
    let update = start(page.handle(), spec(JobKind::Manifest), |job| async move {
        job.cancel.cancelled().await;
        let _ = gate.acquire().await;
        Err(JobError::Cancelled)
    })
    .unwrap();
    let scan = start(page.handle(), spec(JobKind::Scan), |job| async move {
        job.events.send(Event::FindingsAdded { count: 1 }).unwrap();
        Ok(())
    })
    .unwrap();
    // The scan screen is there, the scan itself is not.
    let (name, progress) = page.next();
    assert_eq!(
        (name, &progress["job"]),
        ("sk://scan-progress", &json!(scan))
    );
    assert!(page.is_silent(Duration::from_millis(200)));
    open.add_permits(1);
    // Two jobs do not wait for each other's last event, so these come in any order.
    let mut ends = Vec::new();
    while ends.len() < 2 {
        ends.extend(page.until(|(name, _)| *name == "sk://job-finished").pop());
    }
    assert!(ends.contains(&finished(update, "manifest", "cancelled", Value::Null)));
    assert!(ends.contains(&finished(scan, "scan", "ok", Value::Null)));
}

#[test]
fn a_scan_that_waits_for_the_update_can_be_stopped() {
    let page = page();
    let gate = Arc::new(Semaphore::new(0));
    let open = Arc::clone(&gate);
    let update = start(page.handle(), spec(JobKind::Manifest), |_| async move {
        let _ = gate.acquire().await;
        Ok(())
    })
    .unwrap();
    let scan = start(page.handle(), spec(JobKind::Scan), |_| async { Ok(()) }).unwrap();
    page.state().jobs.cancel(scan);
    let events = page.until_end(scan);
    assert_eq!(
        *events.last().unwrap(),
        finished(scan, "scan", "cancelled", Value::Null)
    );
    open.add_permits(1);
    page.until_end(update);
}

/// A thousand events in a row are not a thousand snapshots, but the last number arrives.
#[test]
fn snapshots_are_throttled_and_the_last_one_arrives() {
    let page = page();
    let begun = Instant::now();
    let job = start(page.handle(), spec(JobKind::Scan), |job| async move {
        let phase = ScanPhase::Measure;
        job.events.send(Event::PhaseStarted { phase }).unwrap();
        for done in 1..=1000 {
            job.events.send(measured(done)).unwrap();
        }
        // The page gets the last number without another event.
        job.cancel.cancelled().await;
        Err(JobError::Cancelled)
    })
    .unwrap();
    let events = page.until(|(name, payload)| {
        *name == "sk://scan-progress"
            && payload["stages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|stage| stage["stage"] == "sizes" && stage["done"] == 1000)
    });
    let snapshots = events
        .iter()
        .filter(|(name, _)| *name == "sk://scan-progress")
        .count();
    // One per 100 ms, the first one and the start of the stage.
    let allowed = begun.elapsed().as_millis() / 100 + 3;
    assert!(snapshots as u128 <= allowed, "{snapshots} > {allowed}");
    page.state().jobs.cancel(job);
    page.until_end(job);
}

/// Nothing happens in the scan, so only the clock can tell the page.
#[test]
fn the_page_learns_that_the_scan_became_slow() {
    let page = page();
    let long_ago = Instant::now()
        .checked_sub(Duration::from_millis(29_700))
        .unwrap();
    let mut spec = spec(JobKind::Scan);
    spec.progress = Some(ScanProgress::new(&ScanOptions::default(), long_ago));
    let job = start(page.handle(), spec, |job| async move {
        job.cancel.cancelled().await;
        Err(JobError::Cancelled)
    })
    .unwrap();
    // On a busy computer the first snapshot may already be a slow one. The exact moment is
    // checked without a real clock, in the tests of `ScanProgress` and `Feed`.
    page.until(|(_, payload)| payload["slow"] == true);
    page.state().jobs.cancel(job);
    page.until_end(job);
}

/// The seam of T-11-09: the question is not an event of the engine.
#[test]
fn the_page_learns_about_the_question_and_the_answer() {
    let page = page();
    let job = endless(page.handle(), JobKind::Scan).unwrap();
    let state = |wanted: &'static str| {
        page.until(move |(_, payload)| payload["state"]["kind"] == wanted);
    };
    state("running");
    let _first = page.state().jobs.ask_about_cloud(question(job));
    state("waiting_cloud");
    assert_eq!(page.state().jobs.answer_about_cloud(job, false), Ok(true));
    state("running");
    let _second = page.state().jobs.ask_about_cloud(question(job));
    page.state().jobs.cancel(job);
    page.until_end(job);
}

/// The JSON of `sk://event` (SPEC-11 §4.2).
#[test]
fn issues_reach_the_page() {
    let page = page();
    let issue = ScanIssue {
        severity: IssueSeverity::Info,
        source: "llm".to_owned(),
        path: None,
        message_key: "llm.cloud_declined".to_owned(),
        message_args: [("count".to_owned(), "3".to_owned())].into(),
    };
    let sent = issue.clone();
    let job = start(page.handle(), spec(JobKind::Backup), |job| async move {
        job.events.send(Event::Issue { issue: sent }).unwrap();
        Ok(())
    })
    .unwrap();
    assert_eq!(
        page.next(),
        (
            "sk://event",
            json!({ "job": job, "event": { "type": "issue", "issue": issue } })
        )
    );
    page.until_end(job);
}
