use sk_core::config::Theme;
use tauri::async_runtime::block_on;

use super::*;
use crate::jobs::test_page::Page;
use crate::test_state::state;

#[test]
fn a_change_answers_with_the_new_settings() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(state(dir.path()));
    let change = |change| block_on(change_setting(page.handle().clone(), page.state(), change));
    let settings = change(SettingChange::Theme(Theme::Dark)).unwrap();
    assert_eq!(settings.config.ui.theme, Theme::Dark);
    assert_eq!(block_on(get_settings(page.state())), Ok(settings));

    let error = change(SettingChange::AddExcludeGlob("*".to_owned())).unwrap_err();
    assert_eq!(
        error,
        CmdError::new("glob_matches_all"),
        "not in the Journal"
    );
}

#[test]
fn a_change_that_was_not_saved_gets_into_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("savekeeper.config.json.tmp")).unwrap();
    let page = Page::new(state(dir.path()));
    let change = change_setting(
        page.handle().clone(),
        page.state(),
        SettingChange::Theme(Theme::Dark),
    );
    let error = block_on(change).unwrap_err();
    assert_eq!(error.code, "config_save_failed");
    assert!(error.journal_id.is_some());
}

#[test]
fn extra_roots_are_checked_in_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = sk_core::config::Config::default();
    config.scan.extra_roots = vec![dir.path().join("gone"), dir.path().to_path_buf()];
    let page = Page::new(crate::test_state::state_with(dir.path(), config));
    let states = block_on(check_extra_roots(page.state())).unwrap();
    assert_eq!(states, [RootState::Missing, RootState::Ok]);
}
