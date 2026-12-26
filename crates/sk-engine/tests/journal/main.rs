//! Kinds of Journal messages (SPEC-01 T-01-10): every row of the tables of
//! SPEC-11 §4.17, the finding for a path, and the ru and en texts.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

mod table;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;
use sk_core::model::{
    Category, Finding, FindingId, IssueSeverity, RegHive, ScanIssue, Sensitivity, Target,
};
use sk_core::template::PathTemplate;
use sk_engine::journal::{classify, finding_for, JournalKind, JournalSection, KNOWN_KEYS};

use table::ROWS;
use IssueSeverity::{Error, Info, Warning};
use JournalKind as Kind;
use JournalSection::{Know, Lost, Minor};

/// An issue of a `key` or `key?reason`.
fn issue(message: &str, severity: IssueSeverity) -> ScanIssue {
    let (key, reason) = message
        .split_once('?')
        .map_or((message, None), |(key, reason)| (key, Some(reason)));
    ScanIssue {
        severity,
        source: "test".to_owned(),
        path: None,
        message_key: key.to_owned(),
        message_args: reason
            .map(|r| ("reason".to_owned(), r.to_owned()))
            .into_iter()
            .collect(),
    }
}

#[test]
fn every_row_of_the_tables() {
    for (section, kind, _, messages) in ROWS {
        assert_eq!(kind.section(), section, "{kind:?}");
        for message in messages {
            // The severity does not matter for a known key.
            for severity in [Error, Warning, Info] {
                assert_eq!(
                    classify(&issue(message, severity)),
                    (section, Some(kind)),
                    "{message}, {severity:?}"
                );
            }
        }
    }
}

#[test]
fn the_reason_matters_only_for_two_keys() {
    let kind = |message| classify(&issue(message, Info)).1;
    assert_eq!(
        kind("issue.games.steam_appmanifest_unreadable?drive_missing"),
        Some(Kind::GamesUnread)
    );
    assert_eq!(
        kind("issue.rules.from_json_empty?duplicate"),
        Some(Kind::AppFoldersUnread)
    );
    assert_eq!(
        kind("issue.games.steam_library_unavailable?missing"),
        Some(Kind::GamesUnread)
    );
    assert_eq!(
        kind("issue.rules.from_json_skipped?drive_missing"),
        Some(Kind::RuleNote)
    );
}

#[test]
fn unknown_keys_go_by_severity() {
    for key in ["issue.scan.new", "collector.fail", "collector.failed.x", ""] {
        assert_eq!(classify(&issue(key, Error)), (Lost, None), "{key}");
        assert_eq!(classify(&issue(key, Warning)), (Know, None), "{key}");
        assert_eq!(classify(&issue(key, Info)), (Minor, None), "{key}");
    }
}

#[test]
fn known_keys_are_the_keys_of_the_tables() {
    let tables: BTreeSet<&str> = ROWS
        .iter()
        .flat_map(|row| row.3)
        .map(|message| message.split('?').next().unwrap())
        .collect();
    let known: BTreeSet<&str> = KNOWN_KEYS.iter().copied().collect();
    assert_eq!(known, tables);
    assert_eq!(known.len(), KNOWN_KEYS.len(), "a key is listed twice");
}

#[test]
fn kinds_are_named_and_ordered_as_in_the_tables() {
    for (_, kind, name, _) in ROWS {
        assert_eq!(serde_json::to_value(kind).unwrap(), name);
    }
    for (section, name) in [(Lost, "lost"), (Know, "know"), (Minor, "minor")] {
        assert_eq!(serde_json::to_value(section).unwrap(), name);
    }
    assert!(ROWS.is_sorted_by(|a, b| (a.0, a.1) < (b.0, b.1)));
}

fn finding(target: Target) -> Finding {
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::UserFiles,
        app: None,
        title: "Test".to_owned(),
        evidence: vec![],
        stats: None,
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: false,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

fn folder(root: &str) -> Finding {
    folder_with(root, &[])
}

fn folder_with(root: &str, include: &[&str]) -> Finding {
    finding(Target::FileSet {
        root: PathTemplate::parse(root).unwrap(),
        resolved: PathBuf::new(),
        include: include.iter().map(|g| (*g).to_owned()).collect(),
        exclude: vec![],
    })
}

/// Root of the finding for `path` among folders with these `roots`.
fn found<'a>(path: &str, roots: &[&'a str]) -> Option<&'a str> {
    let findings: Vec<Finding> = roots.iter().map(|r| folder(r)).collect();
    let id = finding_for(path, &findings)?;
    let index = findings.iter().position(|f| f.id == id).unwrap();
    Some(roots[index])
}

#[test]
fn finding_of_the_folder_or_of_a_folder_around_it() {
    let old = r"{HOME}\Documents\Old";
    assert_eq!(found(old, &[old]), Some(old));
    assert_eq!(found(r"{HOME}\Documents\Old\a\b", &[old]), Some(old));
    for drive in [r"{DRIVE:D}", r"D:\", r"\\nas\share"] {
        assert_eq!(found(drive, &[drive]), Some(drive));
        let inside = format!(r"{}\Old", drive.trim_end_matches('\\'));
        assert_eq!(found(&inside, &[drive]), Some(drive));
    }
    assert_eq!(found(old, &[r"{HOME}\Pictures"]), None);
    assert_eq!(found(old, &[]), None);
    assert_eq!(found("", &[old]), None);
}

#[test]
fn a_finding_inside_the_path_does_not_match() {
    assert_eq!(found(r"D:\Old", &[r"D:\Old\Saves"]), None);
    assert_eq!(
        found(r"D:\Old", &[r"D:\Old\Saves", r"D:\", r"D:\Old\Docs"]),
        Some(r"D:\")
    );
}

#[test]
fn the_closest_finding_wins() {
    let path = r"D:\Work\2019\Photos\Raw";
    let (far, near) = (r"D:\Work", r"D:\Work\2019\Photos");
    let between = r"D:\Work\2019";
    assert_eq!(found(path, &[far, near, between]), Some(near));
    assert_eq!(found(path, &[near, between, far]), Some(near));
    // Two on the same folder: the first in the report.
    let twins = [folder_with(near, &["*.raw"]), folder_with(near, &["*.jpg"])];
    assert_ne!(twins[0].id, twins[1].id);
    assert_eq!(finding_for(path, &twins).as_ref(), Some(&twins[0].id));
}

#[test]
fn whole_names_are_compared() {
    for (path, other) in [
        (r"D:\Older", r"D:\Old"),
        (r"D:\Old", r"D:\Older"),
        (r"D:\Older\a", r"D:\Old"),
        (r"E:\Old", r"D:\Old"),
        (r"{LOCALAPPDATA}\App", r"{APPDATA}\App"),
        (r"{DRIVE:D}\Older", r"{DRIVE:D}\Old"),
    ] {
        assert_eq!(found(path, &[other]), None, "{path}, {other}");
    }
}

#[test]
fn case_is_ignored() {
    for (path, root) in [
        (r"d:\OLD\a", r"D:\old"),
        (r"{HOME}\ДОКУМЕНТЫ\Игры", r"{HOME}\Документы"),
        (r"{HOME}\straßen\ÉTÉ\x", r"{HOME}\Straßen\été"),
    ] {
        assert_eq!(found(path, &[root]), Some(root), "{path}");
    }
}

#[test]
fn files_match_themselves_and_other_targets_never() {
    let config = finding(Target::File {
        path: PathTemplate::parse(r"{HOME}\.gitconfig").unwrap(),
        resolved: PathBuf::new(),
    });
    let registry = finding(Target::Registry {
        hive: RegHive::Hkcu,
        key: r"Software\App".to_owned(),
        recursive: true,
    });
    let id = config.id.clone();
    let findings = [registry, config];
    assert_eq!(finding_for(r"{HOME}\.GitConfig", &findings), Some(id));
    assert_eq!(finding_for(r"{HOME}", &findings), None);
    assert_eq!(finding_for(r"{HOME}\.ssh", &findings), None);
    assert_eq!(finding_for(r"Software\App", &findings), None);
}

/// Text of a full key, from `app/src/i18n/<lang>/<first segment>.json` (SPEC-11 §4.7).
fn text(lang: &str, key: &str) -> Option<String> {
    let (namespace, path) = key.split_once('.')?;
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/i18n")
        .join(lang)
        .join(format!("{namespace}.json"));
    let json: Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).unwrap();
    let value = path
        .split('.')
        .try_fold(&json, |value, name| value.get(name))?;
    value
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .map(str::to_owned)
}

/// `{{arg}}` names of a text.
fn args(text: &str) -> BTreeSet<&str> {
    text.split("{{")
        .skip(1)
        .map(|rest| rest.split_once("}}").unwrap().0)
        .collect()
}

/// Checks that `key` has a text in ru and en with the same arguments.
fn assert_text(key: &str) -> [String; 2] {
    let texts = ["ru", "en"]
        .map(|lang| text(lang, key).unwrap_or_else(|| panic!("`{key}` has no {lang} text")));
    assert_eq!(args(&texts[0]), args(&texts[1]), "`{key}`");
    texts
}

#[test]
fn every_message_has_texts() {
    for key in KNOWN_KEYS {
        assert_text(key);
    }
    // The texts added with the Journal use the argument the code passes.
    let used = BTreeMap::from([
        ("collector.failed", "error"),
        ("collector.panicked", "error"),
        ("classify.panicked", "error"),
        ("measure.panicked", "error"),
        ("report.save_failed", "error"),
        ("issue.scan.bad_exclude_globs", "error"),
        ("issue.scan.measure_failed", "error"),
        ("issue.scan.dirs_unreadable", "count"),
        ("issue.scan.drive_missing", "drive"),
    ]);
    for (key, arg) in used {
        assert_eq!(args(&assert_text(key)[0]), BTreeSet::from([arg]), "{key}");
    }
    assert!(args(&assert_text("issue.scan.reparse_root")[0]).is_empty());
}

#[test]
fn every_kind_and_the_screen_have_texts() {
    for (_, kind, name, _) in ROWS {
        let key = |part: &str| format!("screen.journal.kind.{name}.{part}");
        if kind == Kind::ActionFailed {
            // The title is the text of the error, there is no hint.
            assert_eq!(text("ru", &key("title")), None);
            continue;
        }
        assert!(args(&assert_text(&key("title"))[0]).is_empty(), "{name}");
        let expected = match kind {
            Kind::SearchFailed => BTreeSet::from(["what"]),
            Kind::BackupNotSaved => BTreeSet::from(["count"]),
            _ => BTreeSet::new(),
        };
        assert_eq!(args(&assert_text(&key("hint"))[0]), expected, "{name}");
    }
    for key in [
        "title",
        "section.lost",
        "section.know",
        "section.minor",
        "clean",
        "empty",
        "scan_failed",
        "details",
        "rescan",
        "show_finding",
        "copy",
        "copy_hint",
        "what.rules",
        "what.games",
        "what.system",
        "what.heuristics",
        "kind.search_failed.hint_unknown_source",
    ] {
        assert_text(&format!("screen.journal.{key}"));
    }
}
