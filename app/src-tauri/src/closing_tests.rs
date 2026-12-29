use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{json, Value};
use tauri::async_runtime::block_on;
use tauri::test::MockRuntime;

use super::*;
use crate::error::CmdError;
use crate::jobs::test_page::Page;
use crate::jobs::{self, JobError, JobKind, JobSpec};
use crate::test_state::state;

/// A job that ends when it is asked to, unless it is `deaf`.
fn job(page: &Page, kind: JobKind, deaf: bool) -> JobId {
    let spec = JobSpec {
        kind,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    jobs::start(page.handle(), spec, move |job| async move {
        job.cancel.cancelled().await;
        if deaf {
            std::future::pending::<()>().await;
        }
        Err(JobError::Cancelled)
    })
    .unwrap()
}

fn page(dir: &Path) -> Page {
    Page::new(state(dir))
}

fn asked(kind: &str) -> (&'static str, Value) {
    ("sk://close-requested", json!({ "kind": kind }))
}

/// Presses the cross without the wait for the page.
fn press(page: &Page) -> (Unfinished, Option<CancellationToken>) {
    let state = page.state();
    let unfinished = state.jobs.unfinished().unwrap();
    let shown = state.closing.ask(unfinished.job);
    (unfinished, shown)
}

/// A dialog that counts how often it is opened and gets the answer `close`.
fn dialog(
    opened: &AtomicUsize,
    close: bool,
) -> impl FnOnce(AppHandle<MockRuntime>, CloseKind) -> std::future::Ready<bool> + '_ {
    move |_, _| {
        opened.fetch_add(1, Ordering::Relaxed);
        std::future::ready(close)
    }
}

#[test]
fn the_window_closes_at_once_without_a_scan_or_a_backup() {
    let dir = tempfile::tempdir().unwrap();
    let page = page(dir.path());
    assert!(requested(page.handle()));
    for kind in [JobKind::AddFolder, JobKind::Manifest] {
        let job = job(&page, kind, false);
        assert!(requested(page.handle()), "{kind:?}");
        let events = page.until_end(job);
        assert_eq!(events.last().unwrap().1["outcome"], "cancelled");
        assert_eq!(events.len(), 1, "no question: {events:?}");
    }
}

#[test]
fn the_page_is_asked_and_the_job_goes_on() {
    for (kind, name) in [(JobKind::Scan, "scan"), (JobKind::Backup, "backup")] {
        let dir = tempfile::tempdir().unwrap();
        let page = page(dir.path());
        let job = job(&page, kind, false);
        assert!(!requested(page.handle()));
        assert_eq!(page.next(), asked(name));
        page.state().closing.shown();
        // Again: the page may have been reloaded since then.
        assert!(!requested(page.handle()));
        assert_eq!(page.next(), asked(name));
        let running = page.state().jobs.unfinished().unwrap();
        assert_eq!(running.job, job);
        assert!(!running.ended.is_cancelled());
    }
}

/// The window may be minimized, or behind others.
#[test]
fn every_question_brings_the_window_to_the_front() {
    let dir = tempfile::tempdir().unwrap();
    let page = page(dir.path());
    let fronts = AtomicUsize::new(0);
    let press = || {
        requested_with(page.handle(), |_| {
            // Before the page is asked: it answers at once.
            assert!(page.is_silent(std::time::Duration::ZERO));
            fronts.fetch_add(1, Ordering::Relaxed);
        })
    };
    assert!(press());
    assert_eq!(fronts.load(Ordering::Relaxed), 0, "nothing to ask");

    let job = job(&page, JobKind::Scan, false);
    for presses in 1..=2 {
        assert!(!press());
        assert_eq!(fronts.load(Ordering::Relaxed), presses);
        assert_eq!(page.next(), asked("scan"));
        page.state().closing.shown();
    }

    // The system dialog is open: no new question, but it belongs to the window.
    let shown = page.state().closing.ask(job);
    assert!(shown.is_some() && page.state().closing.system(job, true));
    assert!(!press());
    assert_eq!(fronts.load(Ordering::Relaxed), 3);
    assert!(page.is_silent(std::time::Duration::ZERO));
}

#[test]
fn an_answer_stops_every_job_once() {
    let dir = tempfile::tempdir().unwrap();
    let page = page(dir.path());
    let manifest = job(&page, JobKind::Manifest, false);
    let backup = job(&page, JobKind::Backup, false);
    assert!(!block_on(stop(page.handle())), "nobody has asked");
    assert!(page.state().jobs.unfinished().is_some());

    let (unfinished, _) = press(&page);
    assert_eq!(unfinished.job, backup);
    assert!(block_on(stop(page.handle())));
    assert!(unfinished.ended.is_cancelled());
    let mut ended = [page.next(), page.next()].map(|(_, end)| end["job"].clone());
    let mut jobs = [json!(manifest), json!(backup)];
    ended.sort_by_key(Value::to_string);
    jobs.sort_by_key(Value::to_string);
    assert_eq!(ended, jobs);
    assert!(!block_on(stop(page.handle())), "the job is over");
}

/// Then the window stays: the user has not seen the result yet.
#[test]
fn a_late_answer_does_not_end_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let page = page(dir.path());
    let first = job(&page, JobKind::Scan, false);
    press(&page);
    page.state().jobs.cancel(first);
    page.until_end(first);
    // `confirm`, not `stop`: the mock runtime panics if it is told to exit.
    block_on(confirm(page.handle()));

    // The question was about another scan.
    job(&page, JobKind::Scan, false);
    block_on(confirm(page.handle()));
    assert!(page.state().jobs.unfinished().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_job_that_does_not_end_is_not_waited_for_long() {
    let dir = tempfile::tempdir().unwrap();
    let page = page(dir.path());
    job(&page, JobKind::Backup, true);
    let (unfinished, _) = press(&page);
    let start = tokio::time::Instant::now();
    assert!(stop(page.handle()).await);
    assert_eq!(start.elapsed().as_secs(), 2);
    assert!(!unfinished.ended.is_cancelled());
    // The program is about to end: nothing more to ask, and one end is enough.
    assert!(press(&page).1.is_none());
    assert!(!stop(page.handle()).await);
}

#[tokio::test(start_paused = true)]
async fn a_silent_page_is_replaced_by_a_system_dialog() {
    let dir = tempfile::tempdir().unwrap();
    let page = page(dir.path());
    job(&page, JobKind::Scan, false);
    let opened = AtomicUsize::new(0);
    let count = || opened.load(Ordering::Relaxed);
    let app = || page.handle().clone();

    let (unfinished, shown) = press(&page);
    let start = tokio::time::Instant::now();
    let answer = dialog(&opened, false);
    watch(app(), unfinished.clone(), shown.unwrap(), answer).await;
    assert_eq!((count(), start.elapsed().as_secs()), (1, 3));
    assert!(!unfinished.ended.is_cancelled(), "the user said no");

    // While the dialog is open, the cross does nothing.
    let (_, shown) = press(&page);
    let page_in_dialog = &page;
    let answer = |_, _| async move {
        assert!(press(page_in_dialog).1.is_none());
        false
    };
    watch(app(), unfinished.clone(), shown.unwrap(), answer).await;

    // The page answers in time, or a newer question waits for it.
    for newer in [false, true] {
        let (_, shown) = press(&page);
        if newer {
            press(&page);
        } else {
            page.state().closing.shown();
        }
        let answer = dialog(&opened, false);
        watch(app(), unfinished.clone(), shown.unwrap(), answer).await;
    }
    assert_eq!(count(), 1);

    // The scan ends before the time is up, or while the dialog is open.
    let (_, shown) = press(&page);
    let ended = unfinished.ended.clone();
    let jobs = &page.state().inner().jobs;
    let answer = |_, _| async move {
        jobs.cancel_all();
        ended.cancelled().await;
        true
    };
    watch(app(), unfinished.clone(), shown.unwrap(), answer).await;
    let shown = CancellationToken::new();
    watch(app(), unfinished, shown, dialog(&opened, true)).await;
    assert_eq!(count(), 1);
}

#[test]
fn the_dialog_has_the_texts_of_the_page() {
    for (lang, json) in [
        (Lang::Ru, include_str!("../../src/i18n/ru/screen.json")),
        (Lang::En, include_str!("../../src/i18n/en/screen.json")),
    ] {
        let page: Value = serde_json::from_str(json).unwrap();
        for (kind, name) in [(CloseKind::Scan, "scan"), (CloseKind::Backup, "backup")] {
            let texts = Texts::new(kind, lang);
            let of_page = |key: &str| page["close"][key].as_str().unwrap().to_owned();
            assert_eq!(texts.title, of_page(&format!("{name}_title")));
            assert_eq!(texts.text, of_page(&format!("{name}_text")));
            assert_eq!(texts.keep, of_page(&format!("keep_{name}")));
            assert_eq!(texts.close, of_page("close"));
        }
    }
}
