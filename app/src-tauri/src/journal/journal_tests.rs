//! The buffer and the news for the page.

use std::cell::Cell;
use std::path::Path;
use std::pin::pin;
use std::task::{Context, Waker};

use sk_core::env::Environment;
use sk_core::privacy::MessageCleaner;
use tokio::sync::Semaphore;

use super::dto::{JournalAction, JournalOrigin, JournalRecordDto};
use super::records::tests::issue;
use super::*;

fn records(journal: &Journal) -> Vec<JournalRecordDto> {
    let cleaner = MessageCleaner::new(&Environment::fake(Path::new("/pc")));
    journal.view(None, None).to_dto(&cleaner).records
}

fn ids(journal: &Journal) -> Vec<String> {
    records(journal).into_iter().map(|it| it.id).collect()
}

fn failed(name: &str) -> CmdError {
    CmdError::new("config_save_failed").with_arg("file", name)
}

#[test]
fn a_recorded_error_leads_to_its_record() {
    let journal = Journal::default();
    let error = journal.record(failed("a"));
    let id = error.journal_id.clone().unwrap();
    let [record] = &records(&journal)[..] else {
        panic!("one record");
    };
    assert_eq!(record.id, id);
    assert_eq!(record.origin, JournalOrigin::Action);
    assert!(record.at.is_some());
    assert_eq!(record.details[0].message_key, "error.config_save_failed");
    assert_eq!(record.details[0].args["file"], "a");
    // Through two commands: still one failure.
    assert_eq!(journal.record(error.clone()), error);
    assert_eq!(records(&journal)[0].count, 1);
}

/// The lists of SPEC-11 §4.17 and SPEC-13 §4.7, written out: a code that is lost from `EXPECTED` or added to
/// it by mistake fails here.
#[test]
fn expected_refusals_are_not_recorded() {
    let mut codes = [
        "backup_blocked",
        "busy",
        "cancelled",
        "unknown_partial",
        "not_pending",
        "not_waiting",
        "nothing_to_scan",
        "passphrase_required",
        "huge_file_not_confirmed",
        "bad_glob",
        "glob_matches_all",
        "bad_endpoint",
        "empty_value",
        "folder_unreadable",
        "folder_not_allowed",
        "not_unknown",
        "config_read_only",
        "no_report",
        "scan_unreadable",
        "file_missing",
        "plan_outdated",
        "restore_backup_gone",
        "restore_backup_missing",
        "restore_bad_passphrase",
        "restore_damaged",
        "restore_newer_backup",
        "restore_not_a_backup",
        "restore_not_open",
        "restore_passphrase_required",
        "restore_unsafe",
        "winget_missing",
        "winget_outdated",
    ];
    let journal = Journal::default();
    for code in codes {
        let error = CmdError::new(code);
        assert_eq!(journal.record(error.clone()), error, "{code}");
    }
    assert!(records(&journal).is_empty());
    codes.sort_unstable();
    assert_eq!(codes, EXPECTED);
}

#[test]
fn equal_errors_are_one_record_with_the_last_time_first() {
    let journal = Journal::default();
    let id = |error| journal.record(error).journal_id.unwrap();
    let (a, b) = (id(failed("a")), id(failed("b")));
    let first = records(&journal);
    assert_eq!(ids(&journal), [b.clone(), a.clone()]);
    assert_eq!(id(failed("a")), a);
    assert_eq!(ids(&journal), [a, b]);
    let now = records(&journal);
    assert_eq!((now[0].count, now[0].details_total), (2, 1));
    assert!(now[0].at >= first[1].at);
}

#[test]
fn only_the_last_five_hundred_messages_are_kept() {
    let journal = Journal::default();
    let first = journal.record(failed("first")).journal_id.unwrap();
    let old = journal.record(failed("old")).journal_id.unwrap();
    for n in 0..498 {
        journal.record(failed(&n.to_string()));
    }
    assert_eq!(ids(&journal).len(), 500);
    // The oldest message goes, but the record has a newer one.
    assert_eq!(
        journal.record(failed("first")).journal_id,
        Some(first.clone())
    );
    let now = ids(&journal);
    assert_eq!((now.len(), &now[0]), (500, &first));
    journal.record(failed("more"));
    assert!(!ids(&journal).contains(&old));
    // Its id does not come back for something else.
    assert_ne!(journal.record(failed("old")).journal_id, Some(old));
}

#[test]
fn messages_of_backups() {
    let journal = Journal::default();
    let attention = || journal.view(None, None).attention().backup_attention;
    let [one, two] = [JobId::new_v4(), JobId::new_v4()];
    let denied = issue("heuristic.access_denied", Some(r"D:\a"), &[]);
    let note = issue("llm.cache_error", None, &[]);

    journal.job_started(one, JobKind::Backup);
    journal.issue(one, JobKind::Backup, &denied);
    journal.issue(one, JobKind::Backup, &denied);
    journal.issue(one, JobKind::Backup, &note);
    let has_report = true;
    let findings = 7;
    let end = BackupEnd::NotSaved {
        findings,
        has_report,
    };
    journal.backup_ended(one, end.clone());
    assert_eq!(attention(), 2);
    let not_saved = &records(&journal)[0];
    assert_eq!((not_saved.count, not_saved.details_total), (7, 0));
    assert_eq!(
        not_saved.action,
        Some(JournalAction::OpenReport { job: one })
    );
    assert_eq!(
        ids(&journal),
        ["backup:1", "backup:folders_unread", "backup:cache_reset"]
    );

    // The numbers are about the last backup, the records about all of them. The report of the
    // first one cannot be opened any more.
    journal.job_started(two, JobKind::Backup);
    assert_eq!(attention(), 0);
    assert_eq!(records(&journal)[0].action, None);
    journal.issue(two, JobKind::Backup, &denied);
    assert_eq!(attention(), 1);
    let folders = &records(&journal)[0];
    assert_eq!(
        (folders.id.as_str(), folders.count),
        ("backup:folders_unread", 3)
    );
    journal.backup_ended(two, end);
    journal.backup_ended(two, BackupEnd::Failed(CmdError::new("scan_internal")));
    assert_eq!(attention(), 3);
    assert_eq!(
        ids(&journal)[..4],
        ["backup:3", "backup:2", "backup:folders_unread", "backup:1"]
    );
}

#[test]
fn a_scan_and_a_backup_have_their_own_records() {
    let journal = Journal::default();
    let denied = issue("heuristic.access_denied", Some(r"D:\a"), &[]);
    let backup = JobId::new_v4();
    journal.job_started(backup, JobKind::Backup);
    journal.issue(backup, JobKind::Backup, &denied);
    let report = ScanReport {
        issues: vec![denied],
        ..crate::test_report::report(vec![])
    };
    let view = journal.view(Some(Arc::new(report)), None);
    let cleaner = MessageCleaner::new(&Environment::fake(Path::new("/pc")));
    let ids: Vec<_> = view
        .to_dto(&cleaner)
        .records
        .into_iter()
        .map(|it| it.id)
        .collect();
    assert_eq!(ids, ["backup:folders_unread", "scan:folders_unread"]);
    let JournalChanged {
        scan_attention,
        backup_attention,
    } = view.attention();
    assert_eq!((scan_attention, backup_attention), (1, 1));
}

/// A command has started it, but it fails after the answer of the command.
#[test]
fn the_error_of_a_job_without_a_screen_is_an_action() {
    let journal = Journal::default();
    let error = || Some(failed("a"));
    for kind in [JobKind::Scan, JobKind::Backup] {
        assert_eq!(journal.job_ended(kind, error()), error());
    }
    assert!(records(&journal).is_empty());
    for kind in [JobKind::AddFolder, JobKind::Manifest] {
        assert_eq!(journal.job_ended(kind, None), None);
        let told = journal.job_ended(kind, error()).unwrap();
        assert_eq!(told.journal_id.as_deref(), Some("action:1"));
        let refused = Some(CmdError::new("folder_unreadable"));
        assert_eq!(journal.job_ended(kind, refused.clone()), refused);
    }
}

#[test]
fn news_wait_for_the_pause_and_are_not_lost() {
    let journal = Journal::default();
    let told = Cell::new(0);
    let pauses = Semaphore::new(0);
    let mut telling = pin!(tell_changes(
        &journal,
        || told.set(told.get() + 1),
        || async {
            pauses.acquire().await.unwrap().forget();
        }
    ));
    let mut run = || {
        let waiting = telling
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        assert!(waiting.is_pending());
        told.get()
    };
    assert_eq!(run(), 0, "nothing has happened");
    journal.record(failed("a"));
    assert_eq!(run(), 1);
    for n in 0..100 {
        journal.record(failed(&n.to_string()));
        assert_eq!(run(), 1, "during the pause");
    }
    pauses.add_permits(1);
    assert_eq!(run(), 2, "once for all of them");
    pauses.add_permits(1);
    assert_eq!(run(), 2, "nothing new");
    journal.record(failed("b"));
    assert_eq!(run(), 3);
}
