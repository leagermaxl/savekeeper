//! `report.html` of a fixture (SPEC-10 T-10-13).

#![allow(clippy::unwrap_used)]

use std::path::Path;

use html5ever::tendril::TendrilSink;
use html5ever::tokenizer::TokenizerOpts;
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{parse_document, ParseOpts};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use serde_json::json;
use sk_core::env::{Environment, KnownFolder};
use sk_core::model::{EnvironmentSnapshot, IssueSeverity, ScanIssue};
use sk_core::template::{PathTemplate, Token};
use time::macros::{datetime, offset};

use super::*;
use crate::{BackupStatus, ManifestError};

const WIFI: &str = "00000000000000a3";

/// Everything the report shows, owned.
struct Fixture {
    manifest: BackupManifest,
    state: FilesState,
    warnings: Vec<ExportWarning>,
    not_selected: Vec<ManifestFinding>,
    verify: bool,
}

fn finding(
    id: &str,
    title: &str,
    category: &str,
    status: &str,
    target: serde_json::Value,
) -> ManifestFinding {
    serde_json::from_value(json!({
        "id": id, "title": title, "category": category, "status": status,
        "target": target, "sensitivity": "none",
    }))
    .unwrap()
}

fn files(root: &str) -> serde_json::Value {
    json!({ "kind": "file_set", "root": root, "include": [], "exclude": [] })
}

fn export(id: &str) -> serde_json::Value {
    json!({ "kind": "system_export", "exporter_id": id, "params": {} })
}

impl Fixture {
    /// Nothing is wrong and nothing is saved.
    fn empty() -> Self {
        let environment = EnvironmentSnapshot::from_env(&Environment::fake(Path::new("/pc")));
        let manifest = json!({
            "format": "savekeeper-backup", "schema_version": 1, "status": "complete",
            "backup_id": "7b1c1f4e-2d3a-4b5c-8d9e-0f1a2b3c4d5e",
            "scan_id": "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d",
            "app_version": "0.1.0+g1a2b3c4",
            "created_at": "2026-09-28T14:30:12Z", "finished_at": "2026-09-28T14:41:57Z",
            "container": { "format": "zip", "encrypted": false, "compression_level": 6 },
            "environment": environment, "findings": [], "entries": [], "exports": [],
            "locked": [], "errors": [],
            "totals": { "files": 0, "bytes": 0, "archive_bytes": 0, "locked": 0, "errors": 0 },
            "verification": { "performed": false, "ok": false, "checked_files": 0, "mismatches": [] }
        });
        Self {
            manifest: serde_json::from_value(manifest).unwrap(),
            state: FilesState::default(),
            warnings: vec![],
            not_selected: vec![],
            verify: true,
        }
    }

    /// Something in every table.
    fn full() -> Self {
        let mut fixture = Self::empty();
        let manifest = &mut fixture.manifest;
        manifest.status = BackupStatus::CompleteWithIssues;
        manifest.container.encrypted = true;
        let mut game = finding(
            "00000000000000a1",
            "ELDEN RING — games.title.save",
            "game_save",
            "complete",
            files(r"{APPDATA}\EldenRing"),
        );
        game.app = serde_json::from_value(json!({
            "id": "elden-ring", "name": "ELDEN RING", "kind": "game", "source_ids": {},
            "installed": true, "process_names": [],
        }))
        .unwrap();
        game.archive_dir = Some("files/00000000000000a1".to_owned());
        let mut key = finding(
            "00000000000000a2",
            "PuTTY",
            "app_config",
            "complete",
            json!({ "kind": "registry", "hive": "hkcu", "key": r"Software\PuTTY", "recursive": true }),
        );
        key.archive_path = Some("registry/00000000000000a2.reg".to_owned());
        let mut chrome = finding(
            "00000000000000a4",
            "rules.chrome.profiles",
            "app_data",
            "partial",
            files(r"{LOCALAPPDATA}\Google\Chrome"),
        );
        chrome.archive_dir = Some("files/00000000000000a4".to_owned());
        let nested = finding(
            "00000000000000a5",
            "Nested",
            "app_data",
            "complete",
            files(r"{HOME}\n"),
        );
        let cloud = finding(
            "00000000000000a6",
            "Cloud",
            "user_files",
            "partial",
            files(r"{HOME}\c"),
        );
        let missing = finding(
            "00000000000000a7",
            "Gone",
            "user_files",
            "skipped",
            files(r"{HOME}\g"),
        );
        let wifi = finding(
            WIFI,
            "system.title.wifi",
            "system_settings",
            "complete",
            export("wifi"),
        );
        let drivers = finding(
            "00000000000000a8",
            "system.title.drivers",
            "system_settings",
            "failed",
            export("drivers"),
        );
        manifest.findings = vec![game, key, chrome, nested, cloud, missing, wifi, drivers];
        manifest.exports = serde_json::from_value(json!([
            { "finding_id": WIFI, "exporter_id": "wifi", "params": {}, "files": [],
              "status": "complete", "elevated": false },
            { "finding_id": "00000000000000a8", "exporter_id": "drivers", "params": {},
              "files": [], "status": "elevation_denied", "elevated": false },
        ]))
        .unwrap();
        manifest.locked = serde_json::from_value(json!([
            { "finding_id": "00000000000000a4",
              "source": r"{LOCALAPPDATA}\Google\Chrome\History",
              "processes": [
                  { "name": "chrome.exe", "pid": 1234, "app_name": "Google Chrome" },
                  { "name": "x.exe", "pid": 5, "app_name": "" }] },
            { "finding_id": "00000000000000a4",
              "source": r"{LOCALAPPDATA}\Google\Chrome\Cookies", "processes": [] },
        ]))
        .unwrap();
        manifest.errors = serde_json::from_value(json!([
            { "finding_id": "00000000000000a7", "source": r"{HOME}\g",
              "code": "not_found", "message": "not found" },
            { "finding_id": "00000000000000a6", "source": r"{HOME}\c\film.mkv",
              "code": "cloud_only", "message": "hidden: in the cloud" },
            { "finding_id": "00000000000000a8", "source": null,
              "code": "elevation_denied", "message": "hidden: denied" },
            { "finding_id": null, "source": null, "code": "io", "message": "temporary folder" },
        ]))
        .unwrap();
        manifest.totals.files = 1234;
        manifest.totals.bytes = 3_221_225_472;

        let state = &mut fixture.state;
        for (id, files, bytes) in [
            ("00000000000000a1", 4, 28_311_552),
            ("00000000000000a2", 1, 4312),
            (WIFI, 2, 1900),
            ("00000000000000a4", 1227, 3_192_907_708),
        ] {
            let outcome = state.outcome(&id_of(id));
            (outcome.files, outcome.bytes) = (files, bytes);
        }
        state.outcome(&id_of("00000000000000a5")).saved_elsewhere = true;
        let outcome = state.outcome(&id_of("00000000000000a6"));
        (outcome.cloud_only_files, outcome.cloud_only_bytes) = (2, 1_610_612_736);
        state.add_changed(
            &id_of("00000000000000a1"),
            &PathTemplate::parse(r"{APPDATA}\EldenRing\ER0000.sl2").unwrap(),
        );
        fixture.warnings = vec![warning(
            "issue.system.git_worktree_cloud_only",
            &[("path", r"{DOCUMENTS}\repo\big.bin")],
        )];
        fixture.not_selected = vec![finding(
            "00000000000000b1",
            "Photos",
            "user_files",
            "failed",
            files(r"{PICTURES}\2025"),
        )];
        fixture
    }

    fn render(&self, lang: Lang) -> String {
        render(&Input {
            manifest: &self.manifest,
            state: &self.state,
            warnings: &self.warnings,
            not_selected: &self.not_selected,
            verify: self.verify,
            lang,
            offset: offset!(+3),
        })
        .unwrap()
    }
}

fn id_of(id: &str) -> FindingId {
    serde_json::from_value(json!(id)).unwrap()
}

fn warning(key: &str, args: &[(&str, &str)]) -> ExportWarning {
    ExportWarning {
        finding: id_of(WIFI),
        issue: ScanIssue {
            severity: IssueSeverity::Warning,
            source: "system".to_owned(),
            path: None,
            message_key: key.to_owned(),
            message_args: args
                .iter()
                .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                .collect(),
        },
    }
}

/// Parses like a browser, but accepts no errors.
fn parse(html: &str) -> RcDom {
    let options = ParseOpts {
        tokenizer: TokenizerOpts {
            exact_errors: true,
            ..Default::default()
        },
        tree_builder: TreeBuilderOpts {
            exact_errors: true,
            ..Default::default()
        },
    };
    let dom = parse_document(RcDom::default(), options).one(html);
    assert!(dom.errors.borrow().is_empty(), "{:?}", dom.errors.borrow());
    dom
}

/// Names of all elements and `name=value` of all attributes.
fn markup(node: &Handle, out: &mut Vec<String>) {
    if let NodeData::Element { name, attrs, .. } = &node.data {
        out.push(name.local.to_string());
        for attr in attrs.borrow().iter() {
            out.push(format!("{}={}", attr.name.local, attr.value));
        }
    }
    for child in node.children.borrow().iter() {
        markup(child, out);
    }
}

#[test]
fn full_report() {
    let mut fixture = Fixture::full();
    for (lang, name) in [(Lang::Ru, "report_ru"), (Lang::En, "report_en")] {
        let html = fixture.render(lang);
        parse(&html);
        assert!(!html.contains("hidden:"), "told by another table");
        insta::assert_snapshot!(name, html);
    }
    fixture.manifest.created_at = datetime!(2026-09-28 22:30 UTC);
    assert!(fixture
        .render(Lang::En)
        .contains("2026-09-29 01:30 (UTC+03:00)"));
}

#[test]
fn report_without_findings() {
    let mut fixture = Fixture::empty();
    fixture.verify = false;
    fixture.manifest.exports = serde_json::from_value(json!([
        { "finding_id": WIFI, "exporter_id": "drivers", "params": {}, "files": [],
          "status": "complete", "elevated": true },
        { "finding_id": WIFI, "exporter_id": "checklist", "params": {}, "files": [],
          "status": "complete", "elevated": false },
    ]))
    .unwrap();
    for lang in [Lang::Ru, Lang::En] {
        let html = fixture.render(lang);
        parse(&html);
        let t = lang.texts();
        for shown in [
            t.saved_nothing,
            t.attention_nothing,
            t.not_selected_nothing,
            t.result_complete,
            t.check_off,
            t.not_encrypted,
            t.checklist_file,
        ] {
            assert!(html.contains(shown), "{shown}");
        }
        for hidden in [t.drivers, t.check_pending, t.encrypted, "<table>"] {
            assert!(!html.contains(hidden), "{hidden}");
        }
    }
}

/// Names on the machine may be anything, also HTML.
#[test]
fn everything_from_the_machine_is_escaped() {
    let clean = Fixture::full();
    let mut expected = Vec::new();
    markup(&parse(&clean.render(Lang::Ru)).document, &mut expected);

    let bad = "</td></script><script src=http://x>&amp;\"'<!--\u{0}\u{1b}{{ t.title }}";
    let bad_path = PathTemplate::parse(r"{HOME}\</td><img src=x onerror=y>&'").unwrap();
    let mut fixture = Fixture::full();
    let manifest = &mut fixture.manifest;
    manifest.environment.machine_name = bad.to_owned();
    manifest.environment.os.product = bad.to_owned();
    manifest.app_version = bad.to_owned();
    for finding in manifest
        .findings
        .iter_mut()
        .chain(&mut fixture.not_selected)
    {
        finding.title = bad.to_owned();
        if let Some(app) = &mut finding.app {
            app.name = bad.to_owned();
        }
        if let ManifestTarget::FileSet { root, .. } = &mut finding.target {
            *root = bad_path.clone();
        }
    }
    for file in &mut manifest.locked {
        file.source = bad_path.clone();
        for process in &mut file.processes {
            process.name = bad.to_owned();
            process.app_name = bad.to_owned();
        }
    }
    for error in &mut manifest.errors {
        error.message = bad.to_owned();
        error.source = Some(bad_path.clone());
    }
    fixture.state.changed[0].1 = bad_path;
    fixture.warnings = vec![warning(
        "issue.system.git_worktree_cloud_only",
        &[("path", bad)],
    )];
    let html = fixture.render(Lang::Ru);
    let mut found = Vec::new();
    markup(&parse(&html).document, &mut found);
    assert_eq!(found, expected, "no element or attribute was added");
    assert!(html.contains("{{ t.title }}"));
}

#[test]
fn report_needs_no_network_and_no_scripts() {
    let mut all = Vec::new();
    markup(&parse(&Fixture::full().render(Lang::En)).document, &mut all);
    for item in all {
        for bad in ["script", "link", "img", "a", "iframe", "base"] {
            assert_ne!(item, bad);
        }
        for bad in ["src=", "href=", "on", "style="] {
            assert!(!item.starts_with(bad), "{item}");
        }
    }
}

#[test]
fn long_lists_are_cut() {
    let mut fixture = Fixture::full();
    let error: ManifestError = fixture.manifest.errors[0].clone();
    fixture.manifest.errors = vec![error; MAX_ROWS + 1200];
    let entry = fixture.warnings[0].clone();
    fixture.warnings = vec![entry; MAX_ROWS + 7];
    fixture.not_selected = vec![fixture.not_selected[0].clone(); MAX_ROWS];
    let source = PathTemplate::parse(r"{HOME}\x").unwrap();
    for _ in 0..MAX_ROWS + 2 {
        fixture.state.add_changed(&id_of(WIFI), &source);
    }
    assert_eq!(fixture.state.changed.len(), MAX_ROWS);
    let html = fixture.render(Lang::En);
    parse(&html);
    // Errors and changed files are in the manifest, warnings are not.
    assert!(html.contains("And 1,200 more. The full list is in the file manifest.json."));
    assert!(html.contains("And 3 more. The full list is in the file manifest.json."));
    assert!(html.contains("<p>And 7 more.</p>"));
    assert_eq!(html.matches(" more.").count(), 3);
    assert!(html.matches("<tr>").count() < MAX_ROWS * 4 + 50);
}

#[test]
fn readme_in_two_languages() {
    for format in [BackupFormat::Zip, BackupFormat::Dir] {
        for encrypted in [false, true] {
            let text = readme(format, encrypted).unwrap();
            assert!(text.starts_with('\u{feff}'));
            assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
            assert_eq!(text.contains(".zip.partial"), encrypted);
            assert_eq!(
                text.contains("Распакуйте архив"),
                format == BackupFormat::Zip
            );
            for part in [
                "Как восстановить в SaveKeeper",
                "To restore by hand",
                "{APPDATA}",
            ] {
                assert!(text.contains(part), "{part}");
            }
            assert!(!text.contains("{%") && !text.contains("{{"));
            assert!(text.lines().all(|line| line.chars().count() <= 90));
        }
    }
    insta::assert_snapshot!(
        "readme_zip",
        readme(BackupFormat::Zip, false).unwrap().replace('\r', "")
    );
}

/// How README writes a token up to its argument. A new token does not compile here: add it
/// to the list of the test below too.
fn in_readme(token: &Token) -> String {
    match token {
        Token::Package(_) => "{PACKAGE:".to_owned(),
        // Findings have the letter instead of `*` (SPEC-02 §3.2).
        Token::Drive(_) | Token::AllDrives => "{DRIVE:D}".to_owned(),
        Token::Folder(_)
        | Token::OneDrive
        | Token::Steam
        | Token::GameDir
        | Token::SteamUserId
        | Token::StoreGameId
        | Token::GameDirName => token.to_string(),
    }
}

#[test]
fn readme_explains_every_token() {
    let text = readme(BackupFormat::Zip, false).unwrap();
    let (russian, english) = text.split_once("SaveKeeper - backup of files").unwrap();
    let others = [
        Token::OneDrive,
        Token::Steam,
        Token::GameDir,
        Token::Drive('D'),
        Token::AllDrives,
        Token::Package("name".to_owned()),
        Token::SteamUserId,
        Token::StoreGameId,
        Token::GameDirName,
    ];
    for token in KnownFolder::ALL.map(Token::Folder).iter().chain(&others) {
        let name = in_readme(token);
        for (language, part) in [("ru", russian), ("en", english)] {
            let section = part.split_once("{HOME}  ").unwrap().1;
            let listed = name == "{HOME}" || section.contains(&name);
            assert!(listed, "{name} is not explained ({language})");
        }
    }
}
