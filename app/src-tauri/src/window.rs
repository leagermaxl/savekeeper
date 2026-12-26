//! The main window: it appears with the page already drawn, without a white flash
//! (SPEC-11 §4.11).

use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use tauri::window::Color;
use tauri::{
    App, Error, Manager, Runtime, Theme, WebviewWindow, WebviewWindowBuilder, Window, WindowEvent,
};

use crate::state::AppState;

/// Label of the only window in `tauri.conf.json`.
pub const MAIN: &str = "main";

/// How long the window waits for the page. A page that did not load or broke never asks to be
/// shown, and a program without a window cannot be closed.
const SHOW_ANYWAY: Duration = Duration::from_secs(3);

/// Creates the hidden window, with the background of the current theme and a time limit for
/// staying hidden.
pub fn prepare<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    let window = create(app)?;
    window.set_background_color(Some(background(window.theme()?)))?;
    thread::spawn(move || {
        thread::sleep(SHOW_ANYWAY);
        show(&window);
    });
    Ok(())
}

/// The window of `tauri.conf.json`. Tauri does not create it itself (`"create": false`):
/// the config cannot name a data folder next to the program (SPEC-14 §4.1).
fn create<R: Runtime>(app: &App<R>) -> tauri::Result<WebviewWindow<R>> {
    let windows = &app.config().app.windows;
    let config = windows
        .iter()
        .find(|window| window.label == MAIN)
        .ok_or(Error::WindowNotFound)?;
    let mut builder = WebviewWindowBuilder::from_config(app, config)?;
    let state = app.state::<AppState>();
    let portable = state.data_dir.as_ref().ok().filter(|data| data.portable);
    if let Some(dir) = portable.and_then(|data| webview_dir(&data.root)) {
        builder = builder.data_directory(dir);
    }
    builder.build()
}

/// Where WebView2 keeps its data in portable mode. `None` if the folder cannot be created:
/// then it is `%LOCALAPPDATA%\org.savekeeper.app`, the default of Tauri, as without portable
/// mode.
fn webview_dir(root: &Path) -> Option<PathBuf> {
    let dir = root.join("webview");
    match std::fs::create_dir_all(&dir) {
        Ok(()) => Some(dir),
        Err(error) => {
            tracing::warn!(%error, "WebView2 keeps its data in the Windows profile");
            None
        }
    }
}

/// Shows the window if it is still hidden. Later calls change nothing: the page asks again
/// after every reload, and by then the window may be minimized.
pub fn show<R: Runtime>(window: &WebviewWindow<R>) {
    let shown = window
        .is_visible()
        .and_then(|visible| if visible { Ok(()) } else { window.show() });
    if let Err(error) = shown {
        eprintln!("error: cannot show the window: {error}");
    }
}

/// Keeps the background in step with the theme: it shows at the edges while the window is
/// being resized.
pub fn on_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    if let WindowEvent::ThemeChanged(theme) = event {
        if let Some(window) = window.get_webview_window(window.label()) {
            if let Err(error) = window.set_background_color(Some(background(*theme))) {
                eprintln!("error: cannot set the window background: {error}");
            }
        }
    }
}

/// The role `bg` of `app/src/styles/tokens.css`.
fn background(theme: Theme) -> Color {
    match theme {
        Theme::Dark => Color(0x17, 0x1A, 0x1D, 0xFF),
        _ => Color(0xF6, 0xF7, 0xF8, 0xFF),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_dir_that_cannot_be_created_is_not_used() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("savekeeper-data");
        assert_eq!(webview_dir(&root), Some(root.join("webview")));
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert_eq!(webview_dir(&file), None);
    }

    #[test]
    fn background_is_the_role_of_the_page() {
        let css = include_str!("../../src/styles/tokens.css");
        let roles: Vec<_> = css
            .lines()
            .filter_map(|line| line.trim().strip_prefix("--bg: #"))
            .map(|value| value.trim_end_matches(';').to_owned())
            .collect();
        let hex = |theme| {
            let Color(r, g, b, a) = background(theme);
            assert_eq!(a, 0xFF, "opaque");
            format!("{r:02x}{g:02x}{b:02x}")
        };
        assert_eq!(roles, [hex(Theme::Light), hex(Theme::Dark)]);
    }
}
