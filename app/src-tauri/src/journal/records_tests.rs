//! Records without a buffer and without commands.

use std::path::Path;

use sk_core::env::Environment;
use sk_core::model::{Category, IssueSeverity};
use sk_engine::journal::KNOWN_KEYS;

use super::*;
use crate::test_report::{finding, report};
use JournalSection::{Know, Lost, Minor};

/// Drops nothing from the messages of these tests.
fn cleaner() -> MessageCleaner {
    MessageCleaner::new(&Environment::fake(Path::new("/pc")))
}

/// A message of `rules`; `args` are `name=value`.
pub fn issue(key: &str, path: Option<&str>, args: &[&str]) -> ScanIssue {
    ScanIssue {
        severity: IssueSeverity::Warning,
        source: "rules".to_owned(),
        path: path.map(str::to_owned),
        message_key: key.to_owned(),
        message_args: args
            .iter()
            .map(|arg| arg.split_once('=').unwrap())
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
    }
}

/// An open report with these messages and folders.
fn open(issues: Vec<ScanIssue>, folders: &[&str]) -> View {
    let findings = folders
        .iter()
        .map(|folder| finding(folder, Category::UserFiles))
        .collect();
    View {
        entries: vec![],
        last_backup: None,
        scan: ScanView::Report { reopened: false },
        report: Some(Arc::new(ScanReport {
            issues,
            ..report(findings)
        })),
    }
}

fn records(view: &View) -> Vec<JournalRecordDto> {
    view.to_dto(&cleaner()).records
}

fn only(view: &View) -> JournalRecordDto {
    let mut records = records(view);
    assert_eq!(records.len(), 1, "{records:?}");
    records.remove(0)
}

fn ids(view: &View) -> Vec<String> {
    records(view).into_iter().map(|record| record.id).collect()
}

#[test]
fn every_known_message_has_a_record_named_after_its_kind() {
    for key in KNOWN_KEYS {
        let view = open(vec![issue(key, None, &[])], &[]);
        let record = only(&view);
        let kind = record.kind.unwrap();
        assert_eq!(record.section, kind.section(), "{key}");
        let name = serde_json::to_value(kind).unwrap();
        assert_eq!(record.id, format!("scan:{}", name.as_str().unwrap()));
        assert_eq!((record.origin, record.at), (JournalOrigin::Scan, None));
        assert_eq!(record.source.as_deref(), Some("rules"));
        let attention = u32::from(record.section != Minor);
        assert_eq!(view.scan_attention(), attention, "{key}");
        assert_eq!(view.backup_attention(), 0);
    }
}

#[test]
fn unknown_messages_go_by_severity_and_key() {
    for (severity, section) in [
        (IssueSeverity::Error, Lost),
        (IssueSeverity::Warning, Know),
        (IssueSeverity::Info, Minor),
    ] {
        let new = |key| ScanIssue {
            severity,
            ..issue(key, None, &[])
        };
        let view = open(vec![new("new.a"), new("new.b"), new("new.a")], &[]);
        let records = records(&view);
        let found: Vec<_> = records.iter().map(|it| (&*it.id, it.count)).collect();
        assert_eq!(found, [("scan:new.a", 2), ("scan:new.b", 1)]);
        for record in &records {
            assert_eq!(record.section, section);
            assert_eq!((record.kind, &record.action), (None, &None));
        }
    }
}

#[test]
fn the_records_of_a_scan_have_the_order_of_the_tables() {
    let view = open(
        [
            "scoring.no_evidence",
            "llm.cache_error",
            "issue.scan.bad_exclude_globs",
            "new.key",
            "llm.unreachable",
            "issue.scan.reparse_root",
            "heuristic.access_denied",
            "collector.failed",
            "issue.scan.dirs_unreadable",
        ]
        .map(|key| issue(key, None, &[]))
        .into(),
        &[],
    );
    assert_eq!(
        ids(&view),
        [
            "scan:search_failed",
            "scan:folders_unread",
            "scan:link_skipped",
            "scan:ai_incomplete",
            "scan:exclusions_off",
            "scan:new.key",
            "scan:cache_reset",
            "scan:internal",
        ]
    );
    assert_eq!(view.scan_attention(), 6);
}

#[test]
fn equal_messages_are_one_line() {
    let denied = |path| issue("heuristic.access_denied", Some(path), &[]);
    let record = only(&open(
        vec![denied(r"D:\a"), denied(r"D:\b"), denied(r"D:\a")],
        &[],
    ));
    let paths: Vec<_> = record.details.iter().map(|it| it.path.clone()).collect();
    assert_eq!(paths, [r"D:\a", r"D:\b"].map(|path| Some(path.to_owned())));
    assert_eq!((record.count, record.details_total), (3, 2));

    // Two people, but nobody may see which.
    let record = only(&open(
        vec![denied("/pc/Users/anna/x"), denied("/pc/Users/kim/x")],
        &[],
    ));
    assert_eq!((record.count, record.details_total), (2, 1));
}

#[test]
fn a_hundred_lines_at_most() {
    let many = |count: usize| {
        let denied = |n| issue("heuristic.access_denied", Some(&format!(r"D:\{n}")), &[]);
        open((0..count).map(denied).collect(), &["D:\\"])
    };
    let full = only(&many(100));
    assert_eq!((full.details.len(), full.details_total), (100, 100));
    assert!(full.action.is_some());

    let more = only(&many(12_000));
    assert_eq!((more.details.len(), more.details_total), (100, 12_000));
    assert_eq!(more.count, 12_000);
    assert_eq!(more.details[99].path.as_deref(), Some(r"D:\99"));
    assert_eq!(more.action, None, "the rest may be in other findings");
}

#[test]
fn a_source_only_if_there_is_one() {
    let failed = |source: &str| ScanIssue {
        source: source.to_owned(),
        ..issue("collector.failed", None, &["error=x"])
    };
    let one = only(&open(vec![failed("games"), failed("games")], &[]));
    assert_eq!(one.source.as_deref(), Some("games"));
    let two = only(&open(vec![failed("games"), failed("system")], &[]));
    assert_eq!(two.source, None);
}

#[test]
fn the_button_follows_from_the_kind() {
    let library = "issue.games.steam_library_unavailable";
    let settings = |tab| Some(JournalAction::Settings { tab });
    for (key, args, action) in [
        ("collector.failed", &[][..], Some(JournalAction::Rescan)),
        ("issue.scan.drive_missing", &[], Some(JournalAction::Rescan)),
        (
            library,
            &["reason=drive_missing"],
            Some(JournalAction::Rescan),
        ),
        (library, &["reason=locked"], Some(JournalAction::Rescan)),
        (library, &["reason=parse"], None),
        ("llm.auth_failed", &[], settings(SettingsTab::Ai)),
        (
            "issue.scan.bad_exclude_globs",
            &[],
            settings(SettingsTab::Search),
        ),
        ("issue.scan.reparse_root", &[], None),
        ("report.save_failed", &[], None),
        ("llm.cloud_declined", &[], None),
    ] {
        let view = open(vec![issue(key, Some(r"D:\Old"), args)], &[]);
        assert_eq!(only(&view).action, action, "{key} {args:?}");
    }
}

/// The finding itself is looked for by `sk_engine::journal::finding_for`, which has its own
/// tests.
#[test]
fn the_finding_of_a_message() {
    let folders = [r"D:\Old", r"D:\Old\Games", r"D:\Other"];
    let id = |folder: &str| finding(folder, Category::UserFiles).id;
    let denied = |path| issue("heuristic.access_denied", Some(path), &[]);
    let found = |issues| {
        let record = only(&open(issues, &folders));
        let lines: Vec<_> = record.details.into_iter().map(|it| it.finding).collect();
        (record.action, lines)
    };
    let show = |folder| Some(JournalAction::ShowFinding { id: id(folder) });

    for (path, folder) in [
        (r"D:\Old", r"D:\Old"),
        (r"d:\OLD\sub", r"D:\Old"),
        (r"D:\Old\Games\a", r"D:\Old\Games"),
    ] {
        let expected = (show(folder), vec![Some(id(folder))]);
        assert_eq!(found(vec![denied(path)]), expected, "{path}");
    }
    assert_eq!(found(vec![denied(r"D:\Older")]), (None, vec![None]));
    // One finding for the whole record: also if some lines have none.
    let (action, lines) = found(vec![
        denied(r"D:\Old\a"),
        denied(r"E:\"),
        denied(r"D:\Old\b"),
    ]);
    assert_eq!(action, show(r"D:\Old"));
    assert_eq!(lines, [Some(id(r"D:\Old")), None, Some(id(r"D:\Old"))]);
    // Several: only at the lines.
    let (action, lines) = found(vec![denied(r"D:\Old\a"), denied(r"D:\Other")]);
    assert_eq!(action, None);
    assert_eq!(lines, [Some(id(r"D:\Old")), Some(id(r"D:\Other"))]);
}

/// The open report is another scan.
#[test]
fn messages_without_a_report_have_no_finding() {
    let issues = || vec![issue("heuristic.access_denied", Some(r"D:\Old"), &[])];
    let error = CmdError::new("scan_internal").with_arg("path", "/pc/Users/user/x");
    for scan in [
        ScanView::Running {
            job: JobId::nil(),
            issues: issues(),
        },
        ScanView::Failed {
            error: error.clone(),
            issues: issues(),
        },
    ] {
        let mut view = open(vec![], &[r"D:\Old"]);
        view.scan = scan;
        assert_eq!(view.scan_attention(), 1);
        let dto = view.to_dto(&cleaner());
        assert_eq!(dto.records[0].action, None);
        assert_eq!(dto.records[0].details[0].finding, None);
        if let JournalScan::Failed { error } = dto.scan {
            assert_eq!(error.args["path"], "{HOME}/x");
        }
    }
}

/// The profile folder is named unlike the account (SPEC-11 §8).
#[test]
fn nothing_personal_gets_out() {
    let mut env = Environment::fake(Path::new("/pc"));
    for path in env.known_folders.values_mut() {
        *path = path.to_string_lossy().replace("user", "m.lee").into();
    }
    env.user_name = "maxim".to_owned();
    let key = format!("sk-ant-{}", "a1B2".repeat(8));
    let key = key.as_str();
    let long = "My-Very-Long-Application-Folder";
    let mut view = open(
        vec![
            issue(
                "collector.failed",
                Some("/pc/Users/m.lee/Documents/a"),
                &[
                    &format!("error=/pc/Users/anna/b: maxim@example.com on FAKE-PC, key {key}"),
                    &format!("path=/pc/Users/m.lee/AppData/Roaming/{long}/maxim"),
                    "model=claude-haiku-4-5-20251001",
                ],
            ),
            issue("new.key", Some(r"D:\maxim\FAKE-PC"), &[]),
        ],
        &[],
    );
    view.entries = vec![Entry {
        record: "action:1".to_owned(),
        at: OffsetDateTime::UNIX_EPOCH,
        backup: None,
        content: Content::Action(
            CmdError::new("config_save_failed")
                .with_arg("error", format!("/pc/Users/m.lee/c.json, {key}"))
                .with_arg("reason", key),
        ),
    }];
    let dto = serde_json::to_value(view.to_dto(&MessageCleaner::new(&env))).unwrap();
    let text = dto.to_string();
    for secret in ["maxim", "m.lee", "anna", "example.com", "FAKE-PC", key] {
        assert!(!text.contains(secret), "{secret}: {text}");
    }
    // What identifies nobody stays: a long name is not a token.
    for kept in [long, "claude-haiku-4-5-20251001", "{DOCUMENTS}", "c.json"] {
        assert!(text.contains(kept), "{kept}: {text}");
    }
}
