//! The progress on the taskbar icon (SPEC-11 §4.18).

use std::sync::{Mutex, PoisonError};

use sk_core::events::{BackupPhase, Event};
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Manager, Runtime};

use crate::state::AppState;
use crate::window::MAIN;

/// What the icon shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Look {
    /// Nothing.
    #[default]
    None,
    /// Something is running, nobody knows how long.
    Busy,
    /// So many percent of the current stage.
    Share(u8),
    /// The program waits for the user; the bar stays at this percentage.
    Paused(u8),
    /// The scan or the backup has failed.
    Error,
}

impl From<Look> for ProgressBarState {
    fn from(look: Look) -> Self {
        let (status, progress) = match look {
            Look::None => (ProgressBarStatus::None, None),
            Look::Busy => (ProgressBarStatus::Indeterminate, None),
            Look::Share(percent) => (ProgressBarStatus::Normal, Some(percent)),
            Look::Paused(percent) => (ProgressBarStatus::Paused, Some(percent)),
            // An empty bar has no color.
            Look::Error => (ProgressBarStatus::Error, Some(100)),
        };
        Self {
            status: Some(status),
            progress: progress.map(u64::from),
        }
    }
}

/// How much of the current phase of a backup is done.
#[derive(Debug, Default)]
pub struct Share {
    counted: bool,
    percent: Option<u8>,
}

impl Share {
    /// Takes an event of the backup into account.
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::BackupPhaseStarted { phase } => {
                *self = Self {
                    // The system data has the numbers of the whole backup: they say nothing
                    // about it.
                    counted: matches!(
                        phase,
                        BackupPhase::Files
                            | BackupPhase::Verify
                            | BackupPhase::Encrypt
                            | BackupPhase::CheckEncrypted
                    ),
                    percent: None,
                };
            }
            Event::BackupProgress {
                bytes_done,
                bytes_total,
                ..
            } if self.counted && *bytes_total > 0 => {
                let percent = u128::from(*bytes_done) * 100 / u128::from(*bytes_total);
                self.percent = Some(u8::try_from(percent).unwrap_or(100).min(100));
            }
            _ => {}
        }
    }

    /// `None` if the volume is not known.
    pub fn percent(&self) -> Option<u8> {
        self.percent
    }
}

/// What the icon shows now.
#[derive(Debug, Default)]
pub struct Taskbar(Mutex<Look>);

impl Taskbar {
    #[cfg(test)]
    pub fn look(&self) -> Look {
        *self.0.lock().unwrap()
    }
}

/// Brings the icon in step with the jobs.
pub fn update<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<AppState>();
    // Held to the end: two jobs must not leave an old look. The window does not answer, so
    // there is nobody to wait for.
    let mut shown = state
        .taskbar
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let look = state.jobs.look();
    if *shown == look {
        return;
    }
    *shown = look;
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    if let Err(error) = window.set_progress_bar(look.into()) {
        tracing::warn!(%error, "cannot show the progress on the taskbar");
    }
}

#[cfg(test)]
#[path = "taskbar_tests.rs"]
mod tests;
