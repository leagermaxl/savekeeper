//! The main window: it appears with the page already drawn, without a white flash
//! (SPEC-11 §4.11).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use sk_core::config::{DataDir, Theme as ThemeSetting};
use sk_core::win::window_icon::{self, WindowIconError, WindowIcons};
use tauri::plugin::TauriPlugin;
use tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID;
use tauri::window::Color;
use tauri::{
    App, AppHandle, Error, LogicalSize, Manager, PhysicalSize, Runtime, Theme, UserAttentionType,
    WebviewWindow, WebviewWindowBuilder, Window, WindowEvent,
};
use tauri_plugin_window_state::StateFlags;

use crate::closing;
use crate::state::AppState;
use crate::window_fit::{self, Place};

/// Label of the only window in `tauri.conf.json`.
pub const MAIN: &str = "main";

/// How long the window waits for the page. A page that did not load or broke never asks to be
/// shown, and a program without a window cannot be closed.
const SHOW_ANYWAY: Duration = Duration::from_secs(3);

/// Where the size and the place of the window are kept, in the data folder.
const PLACE: &str = "window-state.json";

/// What of the window is kept. Never `VISIBLE`: the window would appear before the page is drawn
/// (SPEC-11 §4.11).
const KEPT: StateFlags = StateFlags::SIZE
    .union(StateFlags::POSITION)
    .union(StateFlags::MAXIMIZED);

/// The icons that the window uses now (SPEC-14 §4.11).
#[derive(Default)]
struct Icons(Mutex<Option<WindowIcons>>);

/// Creates the hidden window: inside its screen, with its icons, the theme of the settings and
/// its background, and a time limit for staying hidden.
pub fn prepare<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    app.manage(Icons::default());
    let window = create(app)?;
    // The size is set by now: the saved one, or the one of `tauri.conf.json`.
    if let Err(error) = fit_to_screen(&window) {
        tracing::warn!(%error, "the window may be bigger than its screen");
    }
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

/// Brings the hidden window into the work area of its screen, smaller if it must be
/// (SPEC-11 §4.9). A maximized one stays maximized: this is its size after that.
fn fit_to_screen<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    let maximized = window.is_maximized()?;
    if !fit_once(window)? {
        return Ok(());
    }
    // On the way the window may touch a screen with another scale: Windows changes its size then.
    fit_once(window)?;
    // A new place or size takes this away.
    if maximized {
        window.maximize()?;
    }
    Ok(())
}

/// `false` if the window was inside already.
fn fit_once<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<bool> {
    let Some(monitor) = window.current_monitor()? else {
        return Ok(false);
    };
    let (inner, outer) = (window.inner_size()?, window.outer_size()?);
    let frame = PhysicalSize::new(
        outer.width.saturating_sub(inner.width),
        outer.height.saturating_sub(inner.height),
    );
    let position = window.outer_position()?;
    let place = Place { position, inner };
    let new = window_fit::fit(place, frame, Some(monitor.work_area()));
    if new == place {
        return Ok(false);
    }
    if let Some(min) = min_size(window)
        .and_then(|min| window_fit::lower_min(min, new.inner, monitor.scale_factor()))
    {
        window.set_min_size(Some(min))?;
    }
    window.set_position(new.position)?;
    window.set_size(new.inner)?;
    Ok(true)
}

/// The least size of `tauri.conf.json`.
fn min_size<R: Runtime>(window: &WebviewWindow<R>) -> Option<LogicalSize<f64>> {
    let windows = &window.config().app.windows;
    let config = windows.iter().find(|config| config.label == MAIN)?;
    Some(LogicalSize::new(config.min_width?, config.min_height?))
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

/// Brings the window to the front: the user has started the program once more, or has to answer
/// a question. A window that is still hidden appears by itself, with the page already drawn.
pub fn activate<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    let shown = window.is_visible().and_then(|visible| {
        if !visible {
            return Ok(());
        }
        window.unminimize()?;
        window.set_focus()
    });
    if let Err(error) = shown {
        tracing::warn!(%error, "cannot bring the window to the front");
    }
}

/// The plugin that keeps the size and the place of the window in the data folder. `None` if there
/// is no such folder: then the window always opens the same.
pub fn keep_place<R: Runtime>(data: Option<&DataDir>) -> Option<TauriPlugin<R>> {
    // The plugin joins the name to its own folder, and a full path replaces that.
    let file = data?.root.join(PLACE).to_str()?.to_owned();
    let plugin = tauri_plugin_window_state::Builder::new()
        .with_state_flags(KEPT)
        .with_filename(file);
    Some(plugin.build())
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

/// Asks before the window is closed during a scan or a backup.
///
/// Keeps the background in step with the theme: it shows at the edges while the window is
/// being resized. Keeps the icons in step with the scale of the screen.
pub fn on_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let webview = || window.get_webview_window(window.label());
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            if !closing::requested(window.app_handle()) {
                api.prevent_close();
            }
        }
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
    use tauri_plugin_window_state::AppHandleExt;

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
    fn a_kept_window_does_not_appear_before_the_page() {
        assert!(!KEPT.contains(StateFlags::VISIBLE));
        assert!(KEPT.contains(StateFlags::SIZE | StateFlags::POSITION));
        assert!(keep_place::<tauri::test::MockRuntime>(None).is_none());
    }

    /// The plugin has its own folder in the profile; only a full path as the file name replaces
    /// it. The «profile» is a temporary folder here, whatever the plugin does.
    #[test]
    fn the_place_of_the_window_is_in_the_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("profile");
        let state = crate::test_state::state(dir.path());
        let data = state.data_dir.as_ref().unwrap();
        std::fs::create_dir_all(&data.root).unwrap();
        let file = data.root.join("window-state.json");
        let place = serde_json::json!({ MAIN: {
            "width": 1000, "height": 700, "x": 10, "y": 20, "prev_x": 1, "prev_y": 2,
            "maximized": true, "visible": true, "decorated": true, "fullscreen": false,
        }});
        let before = place.to_string();
        std::fs::write(&file, &before).unwrap();

        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().identifier = profile.to_str().unwrap().to_owned();
        let app = tauri::test::mock_builder()
            .plugin(keep_place(Some(data)).unwrap())
            .build(context)
            .unwrap();
        assert_eq!(app.path().app_config_dir().unwrap(), profile);
        app.handle().save_window_state(KEPT).unwrap();

        let after = std::fs::read_to_string(&file).unwrap();
        assert_ne!(after, before, "written again, with line breaks");
        let after: serde_json::Value = serde_json::from_str(&after).unwrap();
        assert_eq!(after, place, "it was read from there too");
        assert_eq!(std::fs::read_dir(&profile).unwrap().count(), 0);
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
