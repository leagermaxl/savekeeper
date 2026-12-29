use std::time::{Duration, Instant};

use sk_engine::ScanOptions;

use super::*;
use crate::error::CmdError;
use crate::jobs::test_page::Page;
use crate::jobs::{self, Answer, CloudConfirmationDto, JobError, JobId, JobKind, JobSpec};
use crate::progress::ScanProgress;
use crate::test_state::state;

fn progress(done: u64, total: u64) -> Event {
    Event::BackupProgress {
        bytes_done: done,
        bytes_total: total,
        files_done: 0,
        files_total: 0,
        current: None,
    }
}

fn phase(phase: BackupPhase) -> Event {
    Event::BackupPhaseStarted { phase }
}

/// A job that sends `events` and then ends with `error` as soon as it is cancelled.
fn job(page: &Page, kind: JobKind, events: Vec<Event>, error: Option<&'static str>) -> JobId {
    let spec = JobSpec {
        kind,
        progress: (kind == JobKind::Scan)
            .then(|| ScanProgress::new(&ScanOptions::default(), Instant::now())),
        crashed: CmdError::new("scan_internal"),
    };
    jobs::start(page.handle(), spec, move |job| async move {
        for event in events {
            let _ = job.events.send(event);
        }
        match error {
            Some(error) => Err(JobError::Failed(CmdError::new(error))),
            None => {
                job.cancel.cancelled().await;
                Err(JobError::Cancelled)
            }
        }
    })
    .unwrap()
}

/// Waits until the icon looks like this.
fn wait_for(page: &Page, look: Look) {
    let start = Instant::now();
    while page.state().taskbar.look() != look {
        let now = page.state().taskbar.look();
        assert!(
            start.elapsed().as_secs() < 60,
            "{now:?} instead of {look:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn only_phases_with_a_known_volume_have_a_share() {
    let mut share = Share::default();
    share.apply(&progress(1, 2));
    assert_eq!(share.percent(), None, "no phase yet");
    for (name, counted) in [
        (BackupPhase::Exports, false),
        (BackupPhase::Registry, false),
        (BackupPhase::Files, true),
        (BackupPhase::Verify, true),
        (BackupPhase::Encrypt, true),
        (BackupPhase::CheckEncrypted, true),
        (BackupPhase::Finish, false),
    ] {
        share.apply(&phase(name));
        assert_eq!(share.percent(), None, "{name:?} starts anew");
        share.apply(&progress(1, 0));
        assert_eq!(share.percent(), None);
        share.apply(&progress(u64::MAX / 2, u64::MAX));
        assert_eq!(share.percent(), counted.then_some(49), "{name:?}");
        share.apply(&progress(3, 2));
        assert_eq!(share.percent(), counted.then_some(100), "{name:?}");
    }
}

#[test]
fn a_scan_is_busy_and_waits_for_the_answer_about_the_cloud() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let scan = job(&page, JobKind::Scan, vec![], None);
    wait_for(&page, Look::Busy);
    let question = CloudConfirmationDto {
        job: scan,
        provider: "anthropic".to_owned(),
        model: "m".to_owned(),
        host: "h".to_owned(),
        item_count: 1,
        peek_count: 0,
        total_bytes: 1,
        est_cost_usd: None,
        sample: vec![],
        can_remember: true,
    };
    let _answer = page.state().jobs.ask_about_cloud(question);
    wait_for(&page, Look::Paused(100));
    page.state().jobs.answer_about_cloud(scan, false).unwrap();
    wait_for(&page, Look::Busy);
    page.state().jobs.cancel(scan);
    wait_for(&page, Look::None);
}

#[test]
fn a_backup_shows_its_share_and_waits_for_locked_files() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let events = vec![phase(BackupPhase::Files), progress(1, 4)];
    let backup = job(&page, JobKind::Backup, events, None);
    wait_for(&page, Look::Share(25));
    let answer = page.state().jobs.wait_for_answer(backup, vec![]);
    wait_for(&page, Look::Paused(25));
    page.state().jobs.answer(backup, Answer::Finish).unwrap();
    drop(answer);
    wait_for(&page, Look::Share(25));
    page.state().jobs.cancel(backup);
    wait_for(&page, Look::None);
}

#[test]
fn an_error_stays_until_the_user_leaves_it() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    for kind in [JobKind::Scan, JobKind::Backup] {
        job(&page, kind, vec![], Some("scan_internal"));
        wait_for(&page, Look::Error);
        // Other jobs change nothing.
        let manifest = job(&page, JobKind::Manifest, vec![], Some("manifest_failed"));
        page.until_end(manifest);
        assert_eq!(page.state().taskbar.look(), Look::Error);
        page.state().jobs.forget_error();
        update(page.handle());
        assert_eq!(page.state().taskbar.look(), Look::None);
    }
    // «Try again».
    job(&page, JobKind::Scan, vec![], Some("scan_internal"));
    wait_for(&page, Look::Error);
    let scan = job(&page, JobKind::Scan, vec![], None);
    wait_for(&page, Look::Busy);
    page.state().jobs.cancel(scan);
    wait_for(&page, Look::None);
}

/// The status is always there: without it the old one would stay.
#[test]
fn every_look_replaces_the_one_before() {
    let shown = |look| ProgressBarState::from(look);
    let none = shown(Look::None);
    assert!(matches!(none.status, Some(ProgressBarStatus::None)));
    let busy = shown(Look::Busy);
    assert!(matches!(
        busy.status,
        Some(ProgressBarStatus::Indeterminate)
    ));
    assert_eq!((none.progress, busy.progress), (None, None));
    let share = shown(Look::Share(7));
    assert!(matches!(share.status, Some(ProgressBarStatus::Normal)));
    let paused = shown(Look::Paused(7));
    assert!(matches!(paused.status, Some(ProgressBarStatus::Paused)));
    assert_eq!((share.progress, paused.progress), (Some(7), Some(7)));
    let error = shown(Look::Error);
    assert!(matches!(error.status, Some(ProgressBarStatus::Error)));
    assert_eq!(error.progress, Some(100));
}
