//! Closing the window during a scan or a backup (SPEC-11 §4.18): the page asks the user, or a
//! system dialog does it if the page is silent.

use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use sk_core::CancellationToken;
use specta::Type;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_specta::Event;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use crate::events::CloseRequested;
use crate::jobs::JobId;
use crate::state::AppState;
use crate::webview2::Lang;
use crate::window::{self, MAIN};

/// How long the page has to show the question.
const SHOWN_WITHIN: Duration = Duration::from_secs(3);

/// How long the stopped jobs have to end.
const ENDED_WITHIN: Duration = Duration::from_secs(2);

/// What would be lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CloseKind {
    /// A scan is running.
    Scan,
    /// A backup is running.
    Backup,
}

/// A running job that must not be stopped without a question.
#[derive(Debug, Clone)]
pub struct Unfinished {
    /// The job.
    pub job: JobId,
    /// What it is.
    pub kind: CloseKind,
    /// Cancelled when the job is over.
    pub ended: CancellationToken,
}

/// The question about closing the window.
#[derive(Default)]
pub struct Closing(Mutex<Closed>);

#[derive(Default)]
struct Closed {
    question: Option<Question>,
    /// The user has agreed: the program is about to end.
    confirmed: bool,
}

struct Question {
    job: JobId,
    /// Cancelled when the page shows the question or a newer press on the cross replaces it.
    shown: CancellationToken,
    /// The system dialog is open.
    system: bool,
}

impl Closing {
    /// The user wants to close the window while `job` is running. `None` if there is nothing
    /// new to ask.
    fn ask(&self, job: JobId) -> Option<CancellationToken> {
        let mut closed = self.lock();
        let open = |question: &Question| question.job == job && question.system;
        if closed.confirmed || closed.question.as_ref().is_some_and(open) {
            return None;
        }
        let shown = CancellationToken::new();
        let question = Question {
            job,
            shown: shown.clone(),
            system: false,
        };
        if let Some(old) = closed.question.replace(question) {
            old.shown.cancel();
        }
        Some(shown)
    }

    /// The page shows the question.
    pub fn shown(&self) {
        if let Some(question) = &self.lock().question {
            question.shown.cancel();
        }
    }

    /// The system dialog opens (`open`) or is closed. `false` if the page has been faster.
    fn system(&self, job: JobId, open: bool) -> bool {
        let mut closed = self.lock();
        match &mut closed.question {
            Some(question) if question.job == job => {
                if open && question.shown.is_cancelled() {
                    return false;
                }
                question.system = open;
                true
            }
            _ => false,
        }
    }

    /// The user agrees to stop `job`. `false` if that was not the question or if it has been
    /// answered already.
    fn confirm(&self, job: JobId) -> bool {
        let mut closed = self.lock();
        let asked = closed.question.as_ref().is_some_and(|it| it.job == job);
        let first = asked && !closed.confirmed;
        closed.confirmed |= asked;
        first
    }

    fn lock(&self) -> MutexGuard<'_, Closed> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The user wants to close the window. `true` if it may be closed at once: then a folder that
/// is being measured and an update of the game database are stopped. Otherwise the user is
/// asked, and [`confirm`] ends the program.
pub fn requested<R: Runtime>(app: &AppHandle<R>) -> bool {
    requested_with(app, window::activate)
}

/// `to_front` makes the window visible, for the question.
fn requested_with<R: Runtime>(app: &AppHandle<R>, to_front: impl FnOnce(&AppHandle<R>)) -> bool {
    let state = app.state::<AppState>();
    let Some(unfinished) = state.jobs.unfinished() else {
        state.jobs.cancel_all();
        return true;
    };
    // The taskbar menu closes a minimized window too. Its page answers as usual, but nobody would
    // see the question.
    to_front(app);
    // A second press asks again: the page may have been reloaded or hang since the first one.
    // A page with an open question only answers.
    if let Some(shown) = state.closing.ask(unfinished.job) {
        let kind = unfinished.kind;
        if let Err(error) = (CloseRequested { kind }).emit(app) {
            tracing::error!(%error, "the page got no question about closing the window");
        }
        tauri::async_runtime::spawn(watch(app.clone(), unfinished, shown, system_dialog));
    }
    false
}

/// Asks with `dialog` if the page does not show the question.
async fn watch<R, D, A>(
    app: AppHandle<R>,
    Unfinished { job, kind, ended }: Unfinished,
    shown: CancellationToken,
    dialog: D,
) where
    R: Runtime,
    D: FnOnce(AppHandle<R>, CloseKind) -> A,
    A: Future<Output = bool>,
{
    tokio::select! {
        () = shown.cancelled() => return,
        () = ended.cancelled() => return,
        () = sleep(SHOWN_WITHIN) => {}
    }
    let state = app.state::<AppState>();
    if !state.closing.system(job, true) {
        return;
    }
    tracing::warn!("the page is silent, a system dialog asks about closing the window");
    let close = dialog(app.clone(), kind).await;
    state.closing.system(job, false);
    if close {
        confirm(&app).await;
    }
}

/// The user agrees to stop the job: ends the program. Without a question, or if the job is
/// over by now, nothing happens.
pub async fn confirm<R: Runtime>(app: &AppHandle<R>) {
    if stop(app).await {
        // Not `std::process::exit`: `RunEvent::Exit` still saves the selection.
        app.exit(0);
    }
}

/// Stops all jobs and waits for their end, but not for long.
async fn stop<R: Runtime>(app: &AppHandle<R>) -> bool {
    let state = app.state::<AppState>();
    let Some(unfinished) = state.jobs.unfinished() else {
        return false;
    };
    if !state.closing.confirm(unfinished.job) {
        return false;
    }
    let jobs = state.jobs.cancel_all();
    let ended = async {
        for job in jobs {
            job.cancelled().await;
        }
    };
    if timeout(ENDED_WITHIN, ended).await.is_err() {
        tracing::warn!("the program ends before its jobs");
    }
    true
}

/// `true` if the user wants to stop the job. Esc and the cross mean «no».
async fn system_dialog<R: Runtime>(app: AppHandle<R>, kind: CloseKind) -> bool {
    // A test must not open windows on the desktop.
    if cfg!(test) {
        return false;
    }
    let state = app.state::<AppState>();
    let windows = state.env().await.map(|env| env.os.ui_language.clone());
    let lang = Lang::chosen(
        state.config().ui.language,
        Lang::new(&windows.unwrap_or_default()),
    );
    let Texts {
        title,
        text,
        keep,
        close,
    } = Texts::new(kind, lang);
    let mut dialog = app
        .dialog()
        .message(format!("{title}\n\n{text}"))
        .title("SaveKeeper")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            close.to_owned(),
            keep.to_owned(),
        ));
    if let Some(window) = app.get_webview_window(MAIN) {
        dialog = dialog.parent(&window);
    }
    let (answer, answered) = oneshot::channel();
    dialog.show(move |close| {
        let _ = answer.send(close);
    });
    answered.await.unwrap_or(false)
}

/// `screen.close.*` of the page: it cannot be asked for them.
struct Texts {
    title: &'static str,
    text: &'static str,
    keep: &'static str,
    close: &'static str,
}

impl Texts {
    fn new(kind: CloseKind, lang: Lang) -> Self {
        let (title, text, keep) = match (kind, lang) {
            (CloseKind::Scan, Lang::Ru) => (
                "Закрыть программу и остановить скан?",
                "Найденное не сохранится.",
                "Продолжить скан",
            ),
            (CloseKind::Scan, Lang::En) => (
                "Close the app and stop the scan?",
                "What was found will not be saved.",
                "Keep scanning",
            ),
            (CloseKind::Backup, Lang::Ru) => (
                "Закрыть программу и остановить бэкап?",
                "Бэкап ещё не завершён. Уже записанное будет удалено.",
                "Продолжить бэкап",
            ),
            (CloseKind::Backup, Lang::En) => (
                "Close the app and stop the backup?",
                "The backup is not finished. What has been written will be deleted.",
                "Keep backing up",
            ),
        };
        let close = match lang {
            Lang::Ru => "Остановить и закрыть",
            Lang::En => "Stop and close",
        };
        Self {
            title,
            text,
            keep,
            close,
        }
    }
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod tests;
