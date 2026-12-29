use serde_json::{json, Value};
use tauri::async_runtime::block_on;

use super::*;
use crate::test_state::{state, state_with};

fn parse(change: Value) -> SettingChange {
    serde_json::from_value(change).unwrap()
}

/// The code of the refusal.
fn apply(config: &mut Config, change: Value) -> Result<(), String> {
    parse(change).apply(config).map_err(|error| error.code)
}

fn saved(state: &AppState) -> Config {
    let path = &state.data_dir.as_ref().unwrap().config_path;
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Every change as the page sends it, with the field it must reach. Nothing else changes.
#[test]
fn every_change_reaches_its_field() {
    let folder = std::env::temp_dir().join("Saves");
    let glob = folder_exclude_glob(&folder);
    let folder = folder.display().to_string();
    for (field, value, at, result) in [
        ("language", json!("en"), "/ui/language", json!("en")),
        ("theme", json!("dark"), "/ui/theme", json!("dark")),
        (
            "add_extra_root",
            json!(&folder),
            "/scan/extra_roots",
            json!([&folder]),
        ),
        (
            "add_exclude_folder",
            json!(&folder),
            "/scan/exclude_globs",
            json!([&glob]),
        ),
        (
            "add_exclude_glob",
            json!(" *.iso "),
            "/scan/exclude_globs",
            json!(["*.iso"]),
        ),
        ("llm_mode", json!("cloud"), "/llm/mode", json!("cloud")),
        (
            "local_model",
            json!("phi "),
            "/llm/local/model",
            json!("phi"),
        ),
        (
            "cloud_model",
            json!("x-1"),
            "/llm/cloud/model",
            json!("x-1"),
        ),
        (
            "content_peek",
            json!(true),
            "/llm/allow_content_peek",
            json!(true),
        ),
        (
            "content_peek_cloud",
            json!(true),
            "/llm/allow_content_peek_cloud",
            json!(true),
        ),
        (
            "confirm_cloud",
            json!(false),
            "/llm/confirm_cloud_each_scan",
            json!(false),
        ),
        (
            "manifest_auto_update",
            json!(false),
            "/games/auto_update",
            json!(false),
        ),
    ] {
        let mut config = Config::default();
        apply(&mut config, json!({ "field": field, "value": value })).unwrap();
        let mut expected = serde_json::to_value(Config::default()).unwrap();
        *expected.pointer_mut(at).unwrap() = result;
        assert_eq!(serde_json::to_value(&config).unwrap(), expected, "{field}");
    }
}

#[test]
fn lines_are_removed_as_they_are() {
    let mut config = Config::default();
    config.scan.extra_roots = vec!["/a".into(), "/A".into()];
    config.scan.exclude_globs = vec!["[".into(), " *.iso".into()];
    config.scan.ignored_templates = vec!["{HOME}/x".into(), "{HOME}/y".into()];
    for (field, value) in [
        ("remove_extra_root", "/a"),
        ("remove_exclude", "["),
        ("restore_ignored", "{HOME}/x"),
        // Another window, or a double click: it is gone already.
        ("remove_exclude", "nothing"),
    ] {
        apply(&mut config, json!({ "field": field, "value": value })).unwrap();
    }
    assert_eq!(config.scan.extra_roots, [PathBuf::from("/A")]);
    assert_eq!(config.scan.exclude_globs, [" *.iso"]);
    assert_eq!(config.scan.ignored_templates, ["{HOME}/y"]);
}

#[test]
fn a_line_is_not_added_twice() {
    let dir = std::env::temp_dir();
    let path = |name: &str| dir.join(name).display().to_string();
    let mut config = Config::default();
    for folder in [path("Saves"), format!("{}/", path("Saves")), path("SAVES")] {
        for field in ["add_extra_root", "add_exclude_folder", "add_exclude_glob"] {
            apply(&mut config, json!({ "field": field, "value": folder })).unwrap();
        }
    }
    for glob in ["*.iso", " *.ISO"] {
        apply(
            &mut config,
            json!({ "field": "add_exclude_glob", "value": glob }),
        )
        .unwrap();
    }
    assert_eq!(config.scan.extra_roots, [dir.join("Saves")]);
    let folder = folder_exclude_glob(&dir.join("Saves"));
    assert_eq!(config.scan.exclude_globs, [folder, "*.iso".to_owned()]);
}

#[test]
fn wrong_values_change_nothing() {
    let server = |endpoint: &str| json!({ "kind": "ollama", "endpoint": endpoint });
    for (field, value, code) in [
        ("add_exclude_glob", json!("a[b"), "bad_glob"),
        ("add_exclude_glob", json!("*.*"), "glob_matches_all"),
        ("add_exclude_glob", json!("  "), "empty_value"),
        ("add_exclude_folder", json!(""), "empty_value"),
        ("add_exclude_folder", json!("Saves"), "folder_unreadable"),
        ("local_server", server("not a url"), "bad_endpoint"),
        ("local_server", server(""), "empty_value"),
        ("local_model", json!(" "), "empty_value"),
        ("cloud_model", json!(""), "empty_value"),
    ] {
        let mut config = Config::default();
        let result = apply(&mut config, json!({ "field": field, "value": value }));
        assert_eq!(result, Err(code.to_owned()), "{field}: {value}");
        assert_eq!(config, Config::default());
    }
}

/// SPEC-08 §4.8.
#[test]
fn a_new_receiver_needs_a_new_consent() {
    let old = Config::default().llm.local.endpoint;
    let server = |kind: &str, endpoint: &str| json!({ "field": "local_server", "value": { "kind": kind, "endpoint": endpoint } });
    let peek = |on: bool| json!({ "field": "content_peek_cloud", "value": on });
    for (change, asks_again) in [
        (server("ollama", &old), false),
        (server("openai_compat", &old), true),
        (server("ollama", "http://10.0.0.5:11434"), true),
        (peek(true), true),
        (peek(false), false),
        (json!({ "field": "local_model", "value": "phi" }), false),
        (json!({ "field": "cloud_model", "value": "x-1" }), false),
    ] {
        let mut config = Config::default();
        config.llm.confirm_cloud_each_scan = false;
        apply(&mut config, change.clone()).unwrap();
        assert_eq!(config.llm.confirm_cloud_each_scan, asks_again, "{change}");
    }
    let mut config = Config::default();
    config.llm.confirm_cloud_each_scan = false;
    config.llm.allow_content_peek_cloud = true;
    apply(&mut config, peek(true)).unwrap();
    assert!(!config.llm.confirm_cloud_each_scan, "nothing new");
}

/// A consent for one receiver is none for another.
#[test]
fn another_mode_asks_again_if_the_data_leave_this_computer() {
    const LOOPBACK: &str = "http://127.0.0.1:11434";
    const FOREIGN: &str = "http://192.168.1.5:11434";
    for (from, to, endpoint, asks_again) in [
        (LlmMode::Off, "cloud", LOOPBACK, true),
        (LlmMode::Local, "cloud", LOOPBACK, true),
        (LlmMode::Local, "cloud", FOREIGN, true),
        (LlmMode::Off, "local", FOREIGN, true),
        (LlmMode::Cloud, "local", FOREIGN, true),
        (LlmMode::Cloud, "local", LOOPBACK, false),
        (LlmMode::Off, "local", LOOPBACK, false),
        (LlmMode::Cloud, "off", FOREIGN, false),
        (LlmMode::Local, "off", FOREIGN, false),
        // The same mode again.
        (LlmMode::Cloud, "cloud", LOOPBACK, false),
        (LlmMode::Local, "local", FOREIGN, false),
    ] {
        let mut config = Config::default();
        config.llm.mode = from;
        config.llm.local.endpoint = endpoint.to_owned();
        config.llm.confirm_cloud_each_scan = false;
        apply(&mut config, json!({ "field": "llm_mode", "value": to })).unwrap();
        assert_eq!(
            config.llm.confirm_cloud_each_scan, asks_again,
            "{from:?} -> {to}, {endpoint}"
        );
    }
}

#[test]
fn a_change_is_saved_and_used() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    block_on(change(&state, SettingChange::Theme(Theme::Dark))).unwrap();
    assert_eq!(state.config().ui.theme, Theme::Dark);
    assert_eq!(saved(&state), *state.config());
}

/// The file is from a newer version or closed: not a byte of it changes.
#[test]
fn a_file_that_was_not_read_is_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let unreadable = ConfigFileState::Unreadable {
        error: "denied".to_owned(),
    };
    for file in [ConfigFileState::Newer, unreadable] {
        let state = AppState {
            config_file: file,
            ..state(dir.path())
        };
        let path = &state.data_dir.as_ref().unwrap().config_path;
        std::fs::write(path, "{ \"schema\": 99 }").unwrap();
        for value in [
            SettingChange::ManifestAutoUpdate(false),
            SettingChange::AddExtraRoot(dir.path().display().to_string()),
        ] {
            let error = block_on(change(&state, value)).unwrap_err();
            assert_eq!(error, CmdError::new("config_read_only"));
        }
        assert_eq!(*state.config(), Config::default());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{ \"schema\": 99 }");
    }
}

/// The flash drive is full or was pulled out.
#[test]
fn a_failed_save_leaves_the_old_value() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    block_on(change(&state, SettingChange::Language(UiLanguage::Ru))).unwrap();
    // The new file is written beside the old one, and here it cannot be.
    std::fs::create_dir(dir.path().join("savekeeper.config.json.tmp")).unwrap();
    let error = block_on(change(&state, SettingChange::Language(UiLanguage::En))).unwrap_err();
    assert_eq!(error.code, "config_save_failed");
    assert!(!error.args["error"].is_empty());
    assert_eq!(state.config().ui.language, UiLanguage::Ru);
    assert_eq!(saved(&state), *state.config());
}

#[test]
fn changes_at_the_same_time_are_all_kept() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(state(dir.path()));
    let changes: Vec<_> = (0..20)
        .map(|number| {
            let state = Arc::clone(&state);
            tauri::async_runtime::spawn(async move {
                change(
                    &state,
                    SettingChange::AddExcludeGlob(format!("*.x{number}")),
                )
                .await
            })
        })
        .collect();
    for made in changes {
        block_on(made).unwrap().unwrap();
    }
    assert_eq!(state.config().scan.exclude_globs.len(), 20);
    assert_eq!(saved(&state), *state.config());
}

/// A folder on a computer that does not answer.
#[test]
fn others_do_not_wait_while_a_folder_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let gone = dir.path().join("gone").display().to_string();
    let error = block_on(async {
        let _somebody_changes = state.changing_config.lock().await;
        change(&state, SettingChange::AddExtraRoot(gone)).await
    });
    assert_eq!(error, Err(CmdError::new("folder_unreadable")));
}

#[test]
fn folders_of_windows_and_of_the_program_are_not_searched() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    let env = block_on(state.env()).unwrap();
    let windows = env.known_folder(KnownFolder::WinDir).unwrap().join("Temp");
    let data = state.data_dir.as_ref().unwrap().root.clone();
    for folder in [windows, data.clone(), data.join("scans")] {
        let folder = folder.display().to_string();
        let error = block_on(change(&state, SettingChange::AddExtraRoot(folder)));
        assert_eq!(error, Err(CmdError::new("folder_not_allowed")));
    }
    let folder = dir.path().display().to_string();
    block_on(change(&state, SettingChange::AddExtraRoot(folder))).unwrap();
    assert_eq!(state.config().scan.extra_roots, [dir.path()]);
}

#[test]
fn exclusions_as_the_page_shows_them() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("Video [old]");
    let glob = folder_exclude_glob(&folder);
    let mut config = Config::default();
    config.scan.exclude_globs = vec![glob.clone(), "  ".into(), "a[b".into(), "*".into()];
    let settings = block_on(current(&state_with(dir.path(), config))).unwrap();
    let exclude = |glob: &str, folder: Option<String>, valid| ExcludeDto {
        glob: glob.to_owned(),
        folder,
        valid,
    };
    assert_eq!(
        settings.excludes,
        [
            exclude(&glob, Some(folder.display().to_string()), true),
            exclude("a[b", None, false),
            exclude("*", None, true),
        ]
    );
}

#[test]
fn json_for_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState {
        key_state: |cloud| ApiKeyState::EnvVar {
            name: cloud.api_key_env.clone(),
        },
        config_file: ConfigFileState::Restored {
            backup: Some("c.bak".to_owned()),
        },
        ..state(dir.path())
    };
    let settings = serde_json::to_value(block_on(current(&state)).unwrap()).unwrap();
    assert_eq!(settings["config"], json!(Config::default()));
    let name = Config::default().llm.cloud.api_key_env;
    assert_eq!(
        settings["api_key"],
        json!({ "kind": "env_var", "name": name })
    );
    assert_eq!(
        settings["file"],
        json!({ "kind": "restored", "backup": "c.bak" })
    );
    assert_eq!(settings["portable"], true);
    let path = dir.path().join("savekeeper.config.json");
    assert_eq!(settings["config_path"], json!(path.display().to_string()));
}

#[test]
fn the_warning_about_the_folder_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState {
        data_dir_warning: Some(DataDirWarning::NotWritable),
        ..state(dir.path())
    };
    let shown = block_on(current(&state)).unwrap();
    assert_eq!(shown.data_dir_warning, Some(DataDirWarning::NotWritable));
}
