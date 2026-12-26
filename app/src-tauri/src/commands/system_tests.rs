use std::path::Path;
use std::sync::Mutex;

use serde_json::json;
use tauri::async_runtime::block_on;

use super::*;
use crate::jobs::test_page::Page;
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
