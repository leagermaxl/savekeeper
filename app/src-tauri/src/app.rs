//! The Tauri application: plugins, commands and the main window.

use tauri::{Builder, Context, Runtime};

use crate::commands;

/// Opens the main window and runs until it is closed.
pub fn run() -> tauri::Result<()> {
    configure(Builder::default()).run(context())
}

/// Plugins and commands. Each command also needs its permission in
/// `capabilities/main.json` and its name in `build.rs`.
fn configure<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![commands::system::app_info])
}

/// `tauri.conf.json`, the capabilities and, in a production build, the frontend.
fn context<R: Runtime>() -> Context<R> {
    tauri::generate_context!()
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
