#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicBool, AtomicUsize};

use sk_core::env::{DriveBus, DriveMedia};

use super::*;

mod archives;
mod folders;

/// Never reached, however busy the computer is.
const NEVER: Limits = Limits {
    silence: Duration::from_secs(3600),
    total: Duration::from_secs(3600),
};

/// Searches in `root` as on a drive.
fn find_in(root: &Path) -> Vec<FoundBackup> {
    let roots = vec![root.to_path_buf()];
    let cancel = CancellationToken::new();
    search(roots, NEVER, &Instant::now, &cancel, scan::drive)
}

fn backup(path: &str, finished_at: Option<i64>) -> FoundBackup {
    FoundBackup {
        path: path.into(),
        size: 1,
        encrypted: false,
        finished_at: finished_at.map(|t| OffsetDateTime::from_unix_timestamp(t).unwrap()),
        machine: None,
        status: None,
    }
}

fn paths(found: &[FoundBackup]) -> Vec<&str> {
    found.iter().map(|b| b.path.to_str().unwrap()).collect()
}

fn wait_for(is_so: impl Fn() -> bool) {
    while !is_so() {
        thread::sleep(Duration::from_millis(1));
    }
}

/// Whether there is a thread for this drive.
fn is_searched(root: &str) -> bool {
    let workers = WORKERS.lock().unwrap();
    let mut workers = workers.iter().filter(|(path, _)| path == Path::new(root));
    workers.any(|(_, worker)| !worker.has_ended())
}

/// Waits like a request to a drive that does not answer.
fn wait_until_set(flag: &AtomicBool) {
    wait_for(|| flag.load(Ordering::SeqCst));
}

#[test]
fn only_local_drives_with_a_file_system_are_searched() {
    let drive = |letter, kind, fs: Option<&str>| DriveInfo {
        letter,
        kind,
        media: DriveMedia::Unknown,
        fs: fs.map(Into::into),
        label: None,
        volume_serial: None,
        total_bytes: 0,
        free_bytes: 0,
        bus: DriveBus::Unknown,
        disk_numbers: vec![],
    };
    let drives = [
        drive('C', DriveKind::Fixed, Some("NTFS")),
        drive('D', DriveKind::CdRom, Some("CDFS")),
        drive('E', DriveKind::Removable, Some("exFAT")),
        drive('F', DriveKind::Removable, None),
        drive('G', DriveKind::Network, Some("NTFS")),
        drive('H', DriveKind::Unknown, Some("NTFS")),
    ];
    assert_eq!(
        roots(&drives),
        [PathBuf::from(r"C:\"), PathBuf::from(r"E:\")]
    );
    assert!(find_backups(&[], &CancellationToken::new()).is_empty());
}

#[test]
fn newest_are_first_and_undated_last() {
    let scan = |root: &Path, _: &Arc<Watch>, found: &mut dyn FnMut(FoundBackup)| {
        let backups = match root.to_str().unwrap() {
            "order-1" => [("b", Some(5)), ("z", None), ("c", Some(7))],
            _ => [("a", None), ("a2", Some(5)), ("d", Some(9))],
        };
        for (path, date) in backups {
            found(backup(path, date));
        }
        Ok(())
    };
    let cancel = CancellationToken::new();
    let roots = vec!["order-1".into(), "order-2".into()];
    let found = search(roots, NEVER, &Instant::now, &cancel, scan);
    assert_eq!(paths(&found), ["d", "c", "a2", "b", "a", "z"]);
}

/// The clock moves only when the other drive is done, so a busy computer changes nothing.
#[test]
fn a_silent_drive_is_given_up_and_the_others_are_not() {
    let release = Arc::new(AtomicBool::new(false));
    let is_found = Arc::new(AtomicBool::new(false));
    let saw_stop = Arc::new(AtomicBool::new(false));
    let scan = {
        let (release, is_found) = (Arc::clone(&release), Arc::clone(&is_found));
        let saw_stop = Arc::clone(&saw_stop);
        move |root: &Path, watch: &Arc<Watch>, found: &mut dyn FnMut(FoundBackup)| {
            if root == Path::new("silent-1") {
                wait_until_set(&release);
                saw_stop.store(watch.answered().is_err(), Ordering::SeqCst);
                // Nobody gets it any more.
                found(backup("late", None));
            } else {
                found(backup("good", None));
                is_found.store(true, Ordering::SeqCst);
            }
            Ok(())
        }
    };
    let start = Instant::now();
    let clock = || match is_found.load(Ordering::SeqCst) {
        true => start + LIMITS.silence,
        false => start,
    };
    let roots = vec!["silent-1".into(), "good-1".into()];
    let found = search(roots, LIMITS, &clock, &CancellationToken::new(), scan);
    assert_eq!(paths(&found), ["good"]);

    assert!(is_searched("silent-1"));
    release.store(true, Ordering::SeqCst);
    wait_for(|| !is_searched("silent-1"));
    assert!(saw_stop.load(Ordering::SeqCst));
}

#[test]
fn a_slow_drive_that_answers_is_waited_for_up_to_the_total() {
    let start = Instant::now();
    let watch = Arc::new(Watch::default());
    let token = Arc::new(());
    let mut search = Search::new("slow".into(), start);
    search.worker = Some(Worker {
        watch: Arc::clone(&watch),
        alive: Arc::downgrade(&token),
    });
    let mut is_late = |seconds| search.is_late(start + Duration::from_secs(seconds), LIMITS);
    for seconds in (2..30).step_by(2) {
        watch.answered().unwrap();
        assert!(!is_late(seconds), "{seconds}");
    }
    watch.answered().unwrap();
    assert!(is_late(30));
    // Without a new answer.
    let mut search = Search::new("silent".into(), start);
    assert!(!search.is_late(start + Duration::from_millis(2999), LIMITS));
    assert!(search.is_late(start + Duration::from_secs(3), LIMITS));
}

#[test]
fn cancelling_does_not_wait_for_a_drive() {
    let release = Arc::new(AtomicBool::new(false));
    let cancel = CancellationToken::new();
    let scan = {
        let (release, cancel) = (Arc::clone(&release), cancel.clone());
        move |_: &Path, _: &Arc<Watch>, found: &mut dyn FnMut(FoundBackup)| {
            found(backup("first", None));
            cancel.cancel();
            wait_until_set(&release);
            Ok(())
        }
    };
    // Would never end otherwise.
    let found = search(vec!["silent-2".into()], NEVER, &Instant::now, &cancel, scan);
    assert_eq!(paths(&found), ["first"]);
    release.store(true, Ordering::SeqCst);
}

/// Two searches at once, for a drive that answers and for one that does not.
#[test]
fn searches_at_once_use_one_thread_after_another() {
    let release = AtomicBool::new(false);
    let release = Arc::new(release);
    let (threads, running) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let find = |limits| {
        let release = Arc::clone(&release);
        let (threads, running) = (Arc::clone(&threads), Arc::clone(&running));
        let scan = move |_: &Path, _: &Arc<Watch>, found: &mut dyn FnMut(FoundBackup)| {
            threads.fetch_add(1, Ordering::SeqCst);
            assert_eq!(running.fetch_add(1, Ordering::SeqCst), 0);
            wait_until_set(&release);
            found(backup("found", None));
            running.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        };
        let roots = vec!["shared-1".into()];
        let cancel = CancellationToken::new();
        search(roots, limits, &Instant::now, &cancel, scan)
    };
    let short = Limits {
        silence: Duration::from_millis(30),
        ..LIMITS
    };
    thread::scope(|scope| {
        let first = scope.spawn(|| find(NEVER));
        wait_for(|| threads.load(Ordering::SeqCst) == 1);
        assert!(find(short).is_empty());
        assert_eq!(threads.load(Ordering::SeqCst), 1);
        let second = scope.spawn(|| find(NEVER));
        release.store(true, Ordering::SeqCst);
        // Both get everything, and giving up the short one has not stopped the first.
        assert_eq!(paths(&first.join().unwrap()), ["found"]);
        assert_eq!(paths(&second.join().unwrap()), ["found"]);
    });
    assert_eq!(threads.load(Ordering::SeqCst), 2);
}

/// Another search may take longer than the limit without an answer.
#[test]
fn a_search_waits_for_another_one_that_gets_answers() {
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let token = Arc::new(());
    let worker = Worker {
        watch: Arc::default(),
        alive: Arc::downgrade(&token),
    };
    let mut first = Search::new("shared-2".into(), start);
    first.start(start, |_| worker.clone());
    let mut second = Search::new("shared-2".into(), start);
    for seconds in (2..20).step_by(2) {
        second.start(at(seconds), |_| unreachable!("there is a thread"));
        worker.watch.answered().unwrap();
        assert!(!second.is_late(at(seconds), LIMITS) && !second.is_done());
    }
    drop(token);
    assert!(first.is_done() && !second.is_done());
    let token = Arc::new(());
    let own = Worker {
        watch: Arc::default(),
        alive: Arc::downgrade(&token),
    };
    second.start(at(20), |_| own.clone());
    // It has all its time.
    own.watch.answered().unwrap();
    assert!(!second.is_late(at(49), LIMITS));
    assert!(second.is_late(at(50), LIMITS));
}

/// The list is refreshed whenever the window gets the focus (§4.7).
#[test]
fn a_drive_that_never_answers_keeps_only_one_thread() {
    let release = Arc::new(AtomicBool::new(false));
    let threads = Arc::new(AtomicUsize::new(0));
    let find = |limits| {
        let (release, threads) = (Arc::clone(&release), Arc::clone(&threads));
        let scan = move |_: &Path, _: &Arc<Watch>, found: &mut dyn FnMut(FoundBackup)| {
            threads.fetch_add(1, Ordering::SeqCst);
            wait_until_set(&release);
            found(backup("found", None));
            Ok(())
        };
        let cancel = CancellationToken::new();
        let roots = vec!["silent-3".into()];
        search(roots, limits, &Instant::now, &cancel, scan)
    };
    let short = Limits {
        silence: Duration::from_millis(30),
        ..LIMITS
    };
    for _ in 0..3 {
        assert!(find(short).is_empty());
    }
    release.store(true, Ordering::SeqCst);
    // As soon as the drive answers, it is searched again.
    assert_eq!(paths(&find(NEVER)), ["found"]);
    assert_eq!(threads.load(Ordering::SeqCst), 2);
}

#[test]
fn a_panic_ends_only_the_search_of_its_drive() {
    let scan = |root: &Path, _: &Arc<Watch>, found: &mut dyn FnMut(FoundBackup)| {
        found(backup(root.to_str().unwrap(), None));
        assert_ne!(root, Path::new("panic-1"), "expected by the test");
        Ok(())
    };
    let roots = vec!["panic-1".into(), "panic-2".into()];
    let cancel = CancellationToken::new();
    let found = search(roots, NEVER, &Instant::now, &cancel, scan);
    assert_eq!(paths(&found), ["panic-1", "panic-2"]);
}
