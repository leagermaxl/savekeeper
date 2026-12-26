//! The main window: it appears with the page already drawn, without a white flash
//! (SPEC-11 §4.11).

use std::thread;
use std::time::Duration;

use tauri::window::Color;
use tauri::{
    App, AppHandle, Manager, Runtime, Theme, UserAttentionType, WebviewWindow, Window, WindowEvent,
};

/// Label of the only window in `tauri.conf.json`.
pub const MAIN: &str = "main";

/// How long the window waits for the page. A page that did not load or broke never asks to be
/// shown, and a program without a window cannot be closed.
const SHOW_ANYWAY: Duration = Duration::from_secs(3);

/// Prepares the hidden window: the background of the current theme, and a time limit for
/// staying hidden.
pub fn prepare<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window(MAIN) else {
        return Ok(());
    };
    window.set_background_color(Some(background(window.theme()?)))?;
    thread::spawn(move || {
        thread::sleep(SHOW_ANYWAY);
        show(&window);
    });
    Ok(())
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
