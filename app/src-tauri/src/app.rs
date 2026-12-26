//! The Tauri application: plugins, commands, events and the main window.

use tauri::{Builder, Context, Runtime};
use tauri_specta::{collect_commands, collect_events};

use crate::{commands, window};

/// Opens the main window and runs until it is closed.
pub fn run() -> tauri::Result<()> {
    configure(Builder::default()).run(context())
}

/// Every command and event of the UI (SPEC-11 §4.1, §4.2): what is missing here neither works
/// nor gets into `app/src/bindings.ts`. After a change run `cargo xtask bindings`.
///
/// A command also needs `allow-<command>` in `capabilities/main.json`, the closed list of
/// SPEC-11 §4.8.
pub fn api<R: Runtime>() -> tauri_specta::Builder<R> {
    tauri_specta::Builder::new()
        .commands(collect_commands![
            commands::system::app_info,
            commands::window::show_window::<tauri::Wry>,
        ])
        .events(collect_events![])
}

/// Plugins, commands and events.
fn configure<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    let api = api();
    builder
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(api.invoke_handler())
        .setup(move |app| {
            // Without this `Event::emit` panics.
            api.mount_events(app);
            window::prepare(app)?;
            Ok(())
        })
        .on_window_event(window::on_event)
}

/// `tauri.conf.json`, the capabilities and, in a production build, the frontend.
fn context<R: Runtime>() -> Context<R> {
    tauri::generate_context!()
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
