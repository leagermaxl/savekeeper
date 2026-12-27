//! The main window: it appears with the page already drawn, without a white flash
//! (SPEC-11 §4.11).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use sk_core::config::Theme as ThemeSetting;
use sk_core::win::window_icon::{self, WindowIconError, WindowIcons};
use tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID;
use tauri::window::Color;
use tauri::{
    App, AppHandle, Error, Manager, Runtime, Theme, UserAttentionType, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};

use crate::state::AppState;

/// Label of the only window in `tauri.conf.json`.
pub const MAIN: &str = "main";

/// How long the window waits for the page. A page that did not load or broke never asks to be
/// shown, and a program without a window cannot be closed.
const SHOW_ANYWAY: Duration = Duration::from_secs(3);

/// The icons that the window uses now (SPEC-14 §4.11).
#[derive(Default)]
struct Icons(Mutex<Option<WindowIcons>>);

/// Creates the hidden window: with its icons, the theme of the settings and its background,
/// and a time limit for staying hidden.
pub fn prepare<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    app.manage(Icons::default());
    let window = create(app)?;
    set_icons(&window);
    // First the theme: it decides what `theme` answers and which one the page sees.
    window.set_theme(window_theme(app.state::<AppState>().config().ui.theme))?;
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

/// Gives the window the icons drawn for the scale of its screen. Tauri sets only the small one,
/// from the biggest layer. If ours cannot be set, the window keeps the icons it has.
fn set_icons<R: Runtime>(window: &WebviewWindow<R>) {
    match load_icons(window) {
        Ok(new) => {
            let icons = window.state::<Icons>();
            // The old ones are destroyed here: the window already has the new ones.
            *icons.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(new);
        }
        Err(error) => tracing::warn!(%error, "the window keeps its icons"),
    }
}

#[cfg(windows)]
fn load_icons<R: Runtime>(window: &WebviewWindow<R>) -> Result<WindowIcons, WindowIconError> {
    // An error only if the window is already closed.
    let hwnd = window.hwnd().map_err(|_| WindowIconError::NoWindow)?;
    window_icon::apply(hwnd.0 as isize, WINDOWS_APP_ICON_RESOURCE_ID)
}

#[cfg(not(windows))]
fn load_icons<R: Runtime>(_: &WebviewWindow<R>) -> Result<WindowIcons, WindowIconError> {
    window_icon::apply(0, WINDOWS_APP_ICON_RESOURCE_ID)
}

/// Shows the window if it is still hidden. Later calls change nothing: the page asks again
/// after every reload, and by then the window may be minimized.
pub fn show<R: Runtime>(window: &WebviewWindow<R>) {
    let shown = window
        .is_visible()
        .and_then(|visible| if visible { Ok(()) } else { window.show() });
    if let Err(error) = shown {
        tracing::error!(%error, "cannot show the window");
    }
}

/// The theme of the settings for the title bar, the dialogs and the page. The background
/// follows in [`on_event`].
pub fn apply_theme<R: Runtime>(app: &AppHandle<R>, theme: ThemeSetting) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    if let Err(error) = window.set_theme(window_theme(theme)) {
        tracing::warn!(%error, "cannot set the theme of the window");
    }
}

/// `None` follows Windows.
fn window_theme(theme: ThemeSetting) -> Option<Theme> {
    match theme {
        ThemeSetting::System => None,
        ThemeSetting::Light => Some(Theme::Light),
        ThemeSetting::Dark => Some(Theme::Dark),
    }
}

/// Flashes the taskbar icon until the user opens the window; nothing if they are in it.
pub fn attract_attention<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    let asked = window.is_focused().and_then(|focused| {
        if focused {
            return Ok(());
        }
        window.request_user_attention(Some(UserAttentionType::Informational))
    });
    if let Err(error) = asked {
        tracing::warn!(%error, "cannot flash the taskbar icon");
    }
}

/// Keeps the background in step with the theme: it shows at the edges while the window is
/// being resized. Keeps the icons in step with the scale of the screen.
pub fn on_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let webview = || window.get_webview_window(window.label());
    match event {
        WindowEvent::ThemeChanged(theme) => {
            if let Some(Err(error)) =
                webview().map(|window| window.set_background_color(Some(background(*theme))))
            {
                tracing::error!(%error, "cannot set the window background");
            }
        }
        WindowEvent::ScaleFactorChanged { .. } => {
            if let Some(window) = webview() {
                set_icons(&window);
            }
        }
        _ => {}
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
    fn the_theme_of_windows_is_followed_only_if_asked() {
        assert_eq!(window_theme(ThemeSetting::System), None);
        assert_eq!(window_theme(ThemeSetting::Light), Some(Theme::Light));
        assert_eq!(window_theme(ThemeSetting::Dark), Some(Theme::Dark));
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
