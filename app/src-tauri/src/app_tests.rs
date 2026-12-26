//! Commands over the real IPC and permission checks, on a runtime without a window.

use std::path::Path;

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{get_ipc_response, mock_builder, MockRuntime, INVOKE_KEY};
use tauri::webview::InvokeRequest;
use tauri::{WebviewWindow, WebviewWindowBuilder};

use super::*;

/// The window of an app configured like the real one. `App` must outlive the window.
///
/// Without a data directory Tauri creates `%LOCALAPPDATA%\org.savekeeper.app` in the real
/// profile, even with `MockRuntime`. The one here stays empty, so all tests share it.
fn window() -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = configure(mock_builder()).build(context()).unwrap();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/app-webview");
    let window = WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .data_directory(std::path::absolute(data).unwrap())
        .build()
        .unwrap();
    (app, window)
}

fn invoke(window: &WebviewWindow<MockRuntime>, cmd: &str) -> Result<Value, Value> {
    let request = InvokeRequest {
        cmd: cmd.to_owned(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "http://tauri.localhost".parse().unwrap(),
        body: InvokeBody::default(),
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

#[test]
fn commands_without_a_permission_are_denied() {
    let (_app, window) = window();
    for cmd in [
        "plugin:dialog|save",
        "plugin:dialog|message",
        "plugin:window|set_title",
    ] {
        let error = invoke(&window, cmd).unwrap_err().to_string();
        assert!(error.contains("not allowed"), "{cmd}: {error}");
    }
}

/// SPEC-11 §4.8 is a closed list: a change here is a change of the spec.
#[test]
fn capabilities_and_csp_match_the_spec() {
    let main: Value = serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
    assert_eq!(main["windows"], json!(["main"]));
    // Web pages from outside get no commands.
    assert_eq!(main.get("remote"), None);
    let (own, foreign): (Vec<_>, Vec<_>) = main["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|permission| permission.as_str().unwrap())
        .partition(|permission| permission.starts_with("allow-"));
    assert_eq!(own, ["allow-app-info"]);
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

#[test]
fn window_and_version_follow_the_spec() {
    let context = context::<MockRuntime>();
    let config = context.config();
    assert_eq!(config.version.as_deref(), None);
    assert_eq!(
        context.package_info().version.to_string(),
        sk_core::version::VERSION
    );
    let [window] = &config.app.windows[..] else {
        panic!("one window: {:?}", config.app.windows);
    };
    assert_eq!(window.label, "main");
    assert_eq!(
        (window.min_width, window.min_height),
        (Some(960.0), Some(600.0))
    );
}
