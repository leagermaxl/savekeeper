//! A saved scan and the running one: only one of them becomes the open report (SPEC-11 §4.1).

use super::*;
use crate::jobs::JobId;

/// A scan that has started.
struct Running {
    job: JobId,
    stop: CancellationToken,
}

impl Running {
    fn start(saved: &Saved) -> Self {
        let options = ScanOptions::default();
        let spec = JobSpec {
            kind: JobKind::Scan,
            progress: Some(ScanProgress::new(&options, std::time::Instant::now())),
            crashed: CmdError::new("scan_internal"),
        };
        let stop = CancellationToken::new();
        let stopped = stop.clone();
        let job = jobs::start(saved.page.handle(), spec, |_| async move {
            stopped.cancelled().await;
            Err(JobError::Cancelled)
        });
        Self {
            job: job.unwrap(),
            stop,
        }
    }

    fn end(self, saved: &Saved) {
        self.stop.cancel();
        saved.page.until_end(self.job);
    }
}

/// What happens while the scan `id` is being read, and the answer. The reading waits until the
/// program knows the user, and it learns that only after `meanwhile`.
fn load_during(saved: &Saved, id: Uuid, meanwhile: impl FnOnce()) -> Result<(), CmdError> {
    let state = saved.page.state();
    let mut context = Context::from_waker(Waker::noop());
    let known = tokio::sync::Semaphore::new(0);
    let mut detection = pin!(state.env.get_or_init(|| async {
        let _known = known.acquire().await;
        Arc::new(environment())
    }));
    assert!(detection.as_mut().poll(&mut context).is_pending());
    let mut reading = pin!(load_scan(saved.page.state(), id));
    assert!(reading.as_mut().poll(&mut context).is_pending());
    meanwhile();
    known.add_permits(1);
    block_on(detection);
    block_on(reading)
}

/// `one` is open with nothing selected, although a finding is recommended; `other` is only
/// saved. The user is not known yet.
fn one_open_and_other_saved() -> (Saved, ScanReport, ScanReport) {
    let mut saved = Saved::new();
    let (first, _) = findings();
    let one = saved.put(&environment(), 1, vec![first.clone()]);
    let other = saved.put(&environment(), 2, vec![first]);
    saved.page = Page::new(AppState {
        env: OnceCell::new(),
        ..state(saved.dir.path(), environment())
    });
    let open = one.clone();
    saved.page.state().open_report(open, BTreeSet::new());
    (saved, one, other)
}

fn assert_open(saved: &Saved, report: &ScanReport) {
    assert_eq!(*saved.get(None).unwrap(), *report);
    assert_eq!(saved.selected(), BTreeSet::new());
}

#[test]
fn nothing_is_opened_during_a_scan() {
    let (saved, one, other) = one_open_and_other_saved();
    let scan = Running::start(&saved);
    // Not even what is open: its place will be taken by the report of the scan.
    for id in [one.scan_id, other.scan_id] {
        assert_eq!(code(saved.load(id)), "busy");
        assert_open(&saved, &one);
    }
    scan.end(&saved);
    saved.load(one.scan_id).unwrap();
    assert_open(&saved, &one);
}

#[test]
fn a_scan_that_starts_during_the_reading_wins() {
    let (saved, one, other) = one_open_and_other_saved();
    let mut scan = None;
    let answer = load_during(&saved, other.scan_id, || {
        scan = Some(Running::start(&saved));
    });
    assert_eq!(code(answer), "busy");
    assert_open(&saved, &one);

    scan.unwrap().end(&saved);
    saved.load(other.scan_id).unwrap();
    assert_eq!(*saved.get(None).unwrap(), other);
}

/// The scan was stopped at once: the user has turned to something else all the same.
#[test]
fn a_scan_that_has_ended_during_the_reading_wins_too() {
    let (saved, one, other) = one_open_and_other_saved();
    let answer = load_during(&saved, other.scan_id, || Running::start(&saved).end(&saved));
    assert_eq!(code(answer), "busy");
    assert_open(&saved, &one);
}

#[test]
fn a_report_that_is_opened_during_the_reading_stays() {
    let (saved, _, other) = one_open_and_other_saved();
    let new = report(vec![findings().0]);
    let answer = load_during(&saved, other.scan_id, || {
        let state = saved.page.state();
        state.open_report(new.clone(), BTreeSet::new());
    });
    assert_eq!(code(answer), "busy");
    assert_open(&saved, &new);
}

/// Without any of that the same reading opens the scan.
#[test]
fn a_change_of_the_selection_does_not_stop_the_opening() {
    let (saved, one, other) = one_open_and_other_saved();
    let first = &one.findings[0];
    let answer = load_during(&saved, other.scan_id, || saved.select(first, true));
    assert_eq!(answer, Ok(()));
    assert_eq!(*saved.get(None).unwrap(), other);
}
