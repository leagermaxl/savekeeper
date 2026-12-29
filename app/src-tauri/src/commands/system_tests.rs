use std::path::Path;
use std::sync::Mutex;

use serde_json::json;
use sk_core::model::Category;
use tauri::async_runtime::block_on;

use super::*;
use crate::jobs::test_page::Page;
use crate::test_report::{finding, report};
use crate::test_state::state;

/// A page with an Explorer that only remembers what it was asked for.
fn page(dir: &Path) -> (Page, Arc<Mutex<Vec<Place>>>) {
    let shown = Arc::new(Mutex::new(Vec::new()));
    let explorer = Arc::clone(&shown);
    let page = Page::new(AppState {
        explorer: Arc::new(move |windows, place| {
            assert!(windows.is_some_and(|windows| windows.ends_with("Windows")));
            explorer.lock().unwrap().push(place.clone());
            Ok(())
        }),
        ..state(dir)
    });
    (page, shown)
}

#[test]
fn explorer_shows_the_files_of_the_program() {
    let dir = tempfile::tempdir().unwrap();
    let (page, shown) = page(dir.path());
    let root = dir.path().join("savekeeper-data");
    let config = dir.path().join("savekeeper.config.json");
    let open = |target| block_on(open_path(page.state(), target));
    assert_eq!(
        open(OpenTarget::ConfigFile),
        Err(CmdError::new("file_missing"))
    );
    std::fs::write(&config, "{}").unwrap();
    for target in [
        OpenTarget::DataDir,
        OpenTarget::LogFile,
        OpenTarget::ConfigFile,
    ] {
        assert_eq!(open(target), Ok(()));
    }
    let places = [
        Place::Folder(root.clone()),
        Place::Folder(root.join("logs")),
        Place::File(config),
    ];
    assert_eq!(*shown.lock().unwrap(), places);
}

#[test]
fn an_explorer_that_did_not_start_gets_into_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let error = block_on(open_path(page.state(), OpenTarget::LogFile)).unwrap_err();
    assert_eq!(error.code, "open_failed");
    assert!(error.journal_id.is_some());
}

/// The page cannot name a path, whatever it sends.
#[test]
fn unknown_targets_are_refused() {
    for target in [
        json!({ "kind": "path", "path": "C:\\Windows" }),
        json!({ "kind": "finding" }),
        json!("C:\\Windows"),
    ] {
        assert!(serde_json::from_value::<OpenTarget>(target).is_err());
    }
}

#[test]
fn explorer_shows_a_finding_of_the_open_report() {
    let dir = tempfile::tempdir().unwrap();
    let (page, shown) = page(dir.path());
    let open = |id: &FindingId| {
        block_on(open_path(
            page.state(),
            OpenTarget::Finding { id: id.clone() },
        ))
        .map_err(|error| error.code)
    };
    let folder = dir.path().join("Saves");
    std::fs::create_dir(&folder).unwrap();
    let at = |template: &str, path: &Path| {
        let mut found = finding(template, Category::UserFiles);
        if let Target::FileSet { resolved, .. } = &mut found.target {
            *resolved = path.to_path_buf();
        }
        found
    };
    let saves = at(r"{HOME}\Saves", &folder);
    let gone = at(r"{HOME}\Gone", &dir.path().join("Gone"));
    let mut export = finding(r"{HOME}\Export", Category::SystemSettings);
    export.target = Target::SystemExport {
        exporter_id: "wifi".to_owned(),
        params: json!({}),
    };
    assert_eq!(open(&saves.id), Err("no_report".to_owned()));
    let findings = vec![saves.clone(), gone.clone(), export.clone()];
    (page.state()).open_report(report(findings), std::collections::BTreeSet::new());
    assert_eq!(open(&saves.id), Ok(()));
    for (id, code) in [
        (&gone.id, "file_missing"),
        (&export.id, "file_missing"),
        (
            &finding(r"{HOME}\Unknown", Category::UserFiles).id,
            "unknown_finding",
        ),
    ] {
        assert_eq!(open(id), Err(code.to_owned()));
    }
    assert_eq!(*shown.lock().unwrap(), [Place::File(folder)]);
}

/// Only files next to the program and addresses of the program (SPEC-11 §4.19).
#[test]
fn licenses_and_pages_are_opened() {
    let dir = tempfile::tempdir().unwrap();
    let (page, shown) = page(dir.path());
    let open = |target: serde_json::Value| {
        let target = serde_json::from_value(target).unwrap();
        block_on(open_path(page.state(), target)).map_err(|error| (error.code, error.journal_id))
    };
    let program = dir.path().join("program");
    let files = [
        ("license", "LICENSE"),
        ("third_party_licenses", "THIRD_PARTY_LICENSES.html"),
    ];
    for (kind, _) in files {
        // An expected refusal: it is not in the Journal.
        let missing = Err(("file_missing".to_owned(), None));
        assert_eq!(open(json!({ "kind": kind })), missing);
    }
    std::fs::create_dir(&program).unwrap();
    for (kind, name) in files {
        std::fs::write(program.join(name), "MIT").unwrap();
        assert_eq!(open(json!({ "kind": kind })), Ok(()));
    }
    let link = |link: &str| json!({ "kind": "link", "link": link });
    assert_eq!(open(link("ludusavi_license")), Ok(()));
    let manifest = AppLink::LudusaviLicense.address().unwrap();
    let places = [
        Place::Text(program.join("LICENSE")),
        Place::Document(program.join("THIRD_PARTY_LICENSES.html")),
        Place::Page(manifest),
    ];
    assert_eq!(*shown.lock().unwrap(), places);

    if env!("CARGO_PKG_REPOSITORY").is_empty() {
        assert_eq!(open(link("project")).unwrap_err().0, "unknown_link");
    }
    let address = link("https://example.com");
    assert!(serde_json::from_value::<OpenTarget>(address).is_err());
}
