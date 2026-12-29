//! Commands over the real IPC and permission checks, on a runtime without a window.

use std::path::Path;

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, MockRuntime, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

use super::*;
use crate::bindings::command_names;
use crate::error::CmdError;
use crate::jobs::{self, JobError, JobKind, JobSpec};
use crate::progress::ScanProgress;

/// The window of an app configured like the real one. `App` must outlive the window.
///
/// Without a data directory Tauri creates `%LOCALAPPDATA%\org.savekeeper.app` in the real
/// profile, even with `MockRuntime`. The one here stays empty, so all tests share it.
fn window() -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    // Neither the keys of the user nor a real AI server.
    let state = AppState {
        secrets: |_| Box::new(sk_llm::EnvStore::new()),
        key_state: |_| sk_llm::ApiKeyState::None,
        llm_candidates: Vec::new(),
        ..AppState::new(Err(CmdError::new("no_data_dir")), None)
    };
    let app = configure(mock_builder(), state).build(context()).unwrap();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/app-webview");
    let window = WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .data_directory(std::path::absolute(data).unwrap())
        .build()
        .unwrap();
    (app, window)
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str) -> Result<Value, Value> {
    invoke_with(window, cmd, json!({}))
}

fn invoke_with(
    window: &WebviewWindow<MockRuntime>,
    cmd: &str,
    args: Value,
) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: cmd.to_owned(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "http://tauri.localhost".parse().unwrap(),
        body: InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_owned(),
    };
    get_ipc_response(window, request).map(|body| body.deserialize().unwrap())
}

#[test]
fn app_info_returns_the_version() {
    let (_app, window) = window();
    let answer = invoke(&window, "app_info").unwrap();
    assert_eq!(answer["info"]["version"], sk_core::version::full());
    assert_eq!(answer["info"]["git_hash"], sk_core::version::GIT_HASH);
    assert!(answer["links"]["ludusavi_manifest"].is_string());
}

/// That the window really appears can only be seen: `MockRuntime` has no windows.
#[test]
fn the_page_may_show_the_window() {
    let (_app, window) = window();
    assert_eq!(invoke(&window, "show_window"), Ok(Value::Null));
}

#[test]
fn the_page_sees_a_scan_and_stops_it() {
    let (app, window) = window();
    api::<MockRuntime>().mount_events(&app);
    assert_eq!(invoke(&window, "get_scan_progress"), Ok(Value::Null));
    let options = sk_engine::ScanOptions::default();
    let spec = JobSpec {
        kind: JobKind::Scan,
        progress: Some(ScanProgress::new(&options, std::time::Instant::now())),
        crashed: CmdError::new("scan_internal"),
    };
    let (tx, stopped) = std::sync::mpsc::channel();
    let job = jobs::start(app.handle(), spec, |job| async move {
        job.cancel.cancelled().await;
        tx.send(()).unwrap();
        // The job is still there: nothing can remove it before the test has looked.
        std::future::pending::<()>().await;
        Err(JobError::Cancelled)
    })
    .unwrap();

    let progress = invoke(&window, "get_scan_progress").unwrap();
    assert_eq!(progress["job"], json!(job));
    assert_eq!(progress["state"], json!({ "kind": "running" }));

    // Unknown: not an error, and the scan goes on.
    let nobody = json!({ "job": jobs::JobId::nil() });
    assert_eq!(invoke_with(&window, "cancel_job", nobody), Ok(Value::Null));
    let progress = invoke(&window, "get_scan_progress").unwrap();
    assert_eq!(progress["state"], json!({ "kind": "running" }));

    let args = json!({ "job": job });
    assert_eq!(invoke_with(&window, "cancel_job", args), Ok(Value::Null));
    stopped
        .recv_timeout(std::time::Duration::from_secs(60))
        .unwrap();
    let progress = invoke(&window, "get_scan_progress").unwrap();
    assert_eq!(progress["state"], json!({ "kind": "stopping" }));
}

/// The arguments have the names the page uses, and nothing here gets as far as a scan or the
/// real profile.
#[test]
fn the_page_reaches_the_commands_of_scans_and_selections() {
    let (app, window) = window();
    let collectors = |on: bool| json!({ "rules": on, "games": on, "system": on, "heuristics": on });
    let start =
        |on| json!({ "opts": { "drives": ["C"], "collectors": collectors(on), "llm": "off" } });
    let id = json!({ "scanId": jobs::JobId::nil() });
    let changes = json!({ "changes": [{ "id": "0123456789abcdef", "selected": true }] });
    for (cmd, args, code) in [
        ("start_scan", start(false), "nothing_to_scan"),
        ("start_scan", start(true), "no_data_dir"),
        ("get_report", json!({ "scanId": null }), "no_report"),
        ("get_report", id.clone(), "unknown_scan"),
        ("load_scan", id, "unknown_scan"),
        ("get_selection", json!({}), "no_report"),
        ("update_selection", changes, "no_report"),
        ("reset_selection", json!({}), "no_report"),
    ] {
        let error = invoke_with(&window, cmd, args).unwrap_err();
        assert_eq!(error["code"], code, "{cmd}: {error}");
    }
    assert_eq!(invoke(&window, "list_recent_scans"), Ok(json!([])));
    let state = app.state::<AppState>();
    assert!(state.env.get().is_none(), "nobody asked for the real one");
    // Only a UUID can name a scan, so a path never gets to the command.
    let path = json!({ "scanId": "..\\..\\secret" });
    let error = invoke_with(&window, "load_scan", path).unwrap_err();
    assert!(error.to_string().contains("invalid args"), "{error}");
}

/// SPEC-11 §4.1: a password or a key among the arguments of a command that has failed.
#[test]
fn arguments_of_commands_do_not_get_into_the_journal() {
    let (app, window) = window();
    let env = sk_core::env::Environment::fake(Path::new("/pc"));
    let state = app.state::<AppState>();
    assert!(state.env.set(std::sync::Arc::new(env)).is_ok());
    let args = json!({ "scanId": jobs::JobId::nil(), "passphrase": "hunter2", "key": "sk-1" });
    let error = invoke_with(&window, "load_scan", args).unwrap_err();
    let journal = invoke(&window, "get_journal").unwrap();
    let record = &journal["records"][0];
    assert_eq!(record["id"], error["journal_id"]);
    assert_eq!(record["details"][0]["message_key"], "error.unknown_scan");
    assert!(!journal.to_string().contains("hunter2"));
    assert!(!journal.to_string().contains("sk-1"));

    let environment = invoke(&window, "get_environment").unwrap();
    assert_eq!(environment["os"]["product"], "Windows 11 Pro");
}

/// The arguments have the names the page uses, and the password is in no answer.
#[test]
fn the_page_reaches_the_commands_of_backups() {
    let (app, window) = window();
    let env = sk_core::env::Environment::fake(Path::new("/pc"));
    let state = app.state::<AppState>();
    assert!(state.env.set(std::sync::Arc::new(env)).is_ok());
    let start = |passphrase: Value| {
        let options = json!({ "format": "zip", "encrypt": true, "huge_file_confirmed": false });
        let target = json!({ "parent_dir": "relative", "name": "backup" });
        json!({ "target": target, "options": options, "passphrase": passphrase })
    };
    let job = json!({ "job": jobs::JobId::nil() });
    for (cmd, args, code) in [
        ("start_backup", start(Value::Null), "passphrase_required"),
        (
            "start_backup",
            start(json!("hunter2")),
            "passphrase_required",
        ),
        ("retry_locked", job.clone(), "not_waiting"),
        ("finalize_backup", job.clone(), "not_waiting"),
    ] {
        let error = invoke_with(&window, cmd, args).unwrap_err();
        assert_eq!(error["code"], code, "{cmd}: {error}");
    }
    // Long enough, but there is no report.
    let error = invoke_with(&window, "start_backup", start(json!("hunter2 hunter2"))).unwrap_err();
    assert!(!error.to_string().contains("hunter2"), "{error}");
    let journal = invoke(&window, "get_journal").unwrap();
    assert!(!journal.to_string().contains("hunter2"), "{journal}");
    for cmd in ["get_locked", "get_backup_result"] {
        assert_eq!(invoke_with(&window, cmd, job.clone()), Ok(Value::Null));
    }
}

/// The arguments have the names the page uses, and the key is in no answer.
#[test]
fn the_page_reaches_the_commands_of_the_ai() {
    let (_app, window) = window();
    let key = json!({ "key": "sk-ant-made-up" });
    let answer = json!({ "job": jobs::JobId::nil(), "send": true, "remember": false });
    for (cmd, args, code) in [
        // The store of this test cannot be written.
        ("set_llm_api_key", key, "key_save_failed"),
        ("clear_llm_api_key", json!({}), "key_delete_failed"),
        (
            "probe_llm_server",
            json!({ "endpoint": "nowhere" }),
            "bad_endpoint",
        ),
        ("answer_cloud_confirmation", answer, "not_pending"),
    ] {
        let error = invoke_with(&window, cmd, args).unwrap_err();
        assert_eq!(error["code"], code, "{cmd}: {error}");
        assert!(!error.to_string().contains("made-up"), "{error}");
    }
    let journal = invoke(&window, "get_journal").unwrap();
    assert!(!journal.to_string().contains("made-up"), "{journal}");
    assert_eq!(invoke(&window, "find_llm_servers"), Ok(json!([])));
    assert_eq!(invoke(&window, "get_cloud_confirmation"), Ok(Value::Null));
    let models = invoke_with(
        &window,
        "get_recommended_models",
        json!({ "installed": null }),
    );
    assert!(models.unwrap()[0]["pull_command"].is_string());
    let preview = invoke_with(&window, "llm_preview", json!({ "mode": "off" })).unwrap();
    assert_eq!(preview["scan_finished_at"], Value::Null);
}

/// A change right before the program is closed.
#[test]
fn the_end_of_the_program_saves_the_selection() {
    let dir = tempfile::tempdir().unwrap();
    let data = sk_core::config::DataDir {
        root: dir.path().to_owned(),
        config_path: dir.path().join("config.json"),
        portable: true,
    };
    let state = AppState::new(Ok(data.clone()), None);
    let report = crate::test_report::report(vec![]);
    let id = report.scan_id;
    std::fs::create_dir(data.scans()).unwrap();
    let path = data.scans().join(format!("{id}.json"));
    std::fs::write(path, serde_json::to_vec(&report).unwrap()).unwrap();
    state.open_report(report, Default::default());
    state.change_selection(|_, _| {}).unwrap();

    let app = tauri::test::mock_app();
    app.manage(state);
    on_run_event(app.handle(), RunEvent::Exit);
    let saved = sk_engine::read_selection(&data.scans(), id).unwrap();
    assert_eq!(saved, Some(Default::default()));
}

#[test]
fn commands_without_a_permission_are_denied() {
    let (_app, window) = window();
    for cmd in [
        "plugin:dialog|save",
        "plugin:dialog|message",
        "plugin:window|set_title",
        "plugin:window|show",
        // Not «not found»: the list of `build.rs` is in force for the app's own commands.
        "no_such_command",
    ] {
        let error = invoke(&window, cmd).unwrap_err().to_string();
        assert!(error.contains("not allowed"), "{cmd}: {error}");
    }
}

/// A command without a permission is always denied, and one that Tauri does not know is
/// useless: `api` and `capabilities/main.json` name the same commands.
#[test]
fn every_command_has_its_permission() {
    let main: Value = serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
    let mut allowed: Vec<_> = main["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|permission| permission.as_str().unwrap().strip_prefix("allow-"))
        .collect();
    allowed.sort();
    let mut commands: Vec<_> = command_names(&api::<MockRuntime>())
        .iter()
        .map(|command| command.replace('_', "-"))
        .collect();
    commands.sort();
    assert_eq!(allowed, commands);
}

/// SPEC-11 §4.8 is a closed list: a change here is a change of the spec.
#[test]
fn capabilities_and_csp_match_the_spec() {
    let main: Value = serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
    assert_eq!(main["windows"], json!(["main"]));
    // Web pages from outside get no commands.
    assert_eq!(main.get("remote"), None);
    let foreign: Vec<_> = main["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|permission| permission.as_str().unwrap())
        .filter(|permission| !permission.starts_with("allow-"))
        .collect();
    assert_eq!(
        foreign,
        [
            "core:default",
            "core:event:default",
            "core:window:allow-close",
            "dialog:allow-open"
        ]
    );

    let context = context::<MockRuntime>();
    let security = &context.config().app.security;
    // An empty list would enable every file in `capabilities/`.
    assert_eq!(
        serde_json::to_value(&security.capabilities).unwrap(),
        json!(["main"])
    );
    assert_eq!(
        security.csp.as_ref().unwrap().to_string(),
        "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data:; connect-src ipc: http://ipc.localhost; object-src 'none'; \
         frame-ancestors 'none'"
    );
    assert!(!context.config().app.with_global_tauri);
}

/// SPEC-14 §4.1. Only portable mode: in the other ones Tauri creates its default folder in the
/// real profile.
#[test]
fn webview_data_is_next_to_a_portable_program() {
    let dir = tempfile::tempdir().unwrap();
    let data = sk_core::config::DataDir {
        root: dir.path().join("savekeeper-data"),
        config_path: dir.path().join("config.json"),
        portable: true,
    };
    let state = AppState::new(Ok(data.clone()), None);
    let app = configure(mock_builder(), state).build(context()).unwrap();
    assert!(!data.root.exists());
    window::prepare(&app).unwrap();
    assert!(app.get_webview_window(window::MAIN).is_some());
    assert!(data.root.join("webview").is_dir());
}

/// SPEC-14 NFR-14-04. A `RUSTFLAGS` variable switches off the flags of `.cargo/config.toml`.
#[cfg(all(windows, target_env = "msvc"))]
#[test]
fn the_crt_is_static() {
    let is_static = cfg!(target_feature = "crt-static");
    assert!(is_static, "is RUSTFLAGS set?");
}

#[test]
fn window_and_version_follow_the_spec() {
    let context = context::<MockRuntime>();
    let config = context.config();
    assert!(!config.bundle.active, "one portable exe, no installer");
    assert_eq!(config.version.as_deref(), None);
    assert_eq!(
        context.package_info().version.to_string(),
        sk_core::version::VERSION
    );
    let [window] = &config.app.windows[..] else {
        panic!("one window: {:?}", config.app.windows);
    };
    assert_eq!(window.label, crate::window::MAIN);
    // `crate::window` creates it, with its data folder.
    assert!(!window.create);
    assert!(
        !window.visible,
        "shown after the first paint, `crate::window`"
    );
    assert_eq!(
        (window.min_width, window.min_height),
        (Some(960.0), Some(600.0))
    );
}
