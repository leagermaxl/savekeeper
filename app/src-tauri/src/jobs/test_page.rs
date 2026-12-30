//! An application without a window whose events the test receives instead of a page.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::Value;
use tauri::test::{mock_app, MockRuntime};
use tauri::{AppHandle, Listener, Manager, State};
use tauri_specta::Event;

use super::cloud::tests::question;
use super::{CloudConfirmationDto, JobId};
use crate::events::CloudConfirmationAsked;
use crate::state::AppState;

/// Longer than anything here takes on a busy computer.
const LIMIT: Duration = Duration::from_secs(60);

/// The name of an event and its JSON.
pub type Received = (&'static str, Value);

/// The scan `job` asks about the cloud and waits for the answer.
pub async fn ask(app: &AppHandle<MockRuntime>, job: JobId, can_remember: bool) {
    let confirmation = CloudConfirmationDto {
        can_remember,
        ..question(job)
    };
    let jobs = &app.state::<AppState>().inner().jobs;
    let answer = jobs.ask_about_cloud(confirmation.clone());
    CloudConfirmationAsked { confirmation }.emit(app).unwrap();
    let _ = answer.await;
}

pub struct Page {
    app: tauri::App<MockRuntime>,
    events: Receiver<Received>,
}

impl Page {
    pub fn new(state: AppState) -> Self {
        Self::with_api(state, &crate::app::api())
    }

    /// Sending an event that `api` does not have panics.
    pub fn with_api(state: AppState, api: &tauri_specta::Builder<MockRuntime>) -> Self {
        let app = mock_app();
        app.manage(state);
        api.mount_events(&app);
        let (tx, events) = channel();
        for name in [
            "sk://event",
            "sk://scan-progress",
            "sk://manifest-updated",
            "sk://backup-locked",
            "sk://cloud-confirmation",
            "sk://backup-finished",
            "sk://user-finding",
            "sk://restore-opened",
            "sk://restore-programs-finished",
            "sk://close-requested",
            "sk://job-finished",
        ] {
            let tx = tx.clone();
            app.listen_any(name, move |event| {
                let payload = serde_json::from_str(event.payload()).unwrap();
                let _ = tx.send((name, payload));
            });
        }
        Self { app, events }
    }

    pub fn handle(&self) -> &AppHandle<MockRuntime> {
        self.app.handle()
    }

    pub fn state(&self) -> State<'_, AppState> {
        self.app.state()
    }

    /// The next event of any job.
    pub fn next(&self) -> Received {
        self.events.recv_timeout(LIMIT).unwrap()
    }

    /// Events up to the first one that `wanted` accepts, with it.
    pub fn until(&self, wanted: impl Fn(&Received) -> bool) -> Vec<Received> {
        let mut seen = Vec::new();
        loop {
            seen.push(self.next());
            if seen.last().is_some_and(&wanted) {
                return seen;
            }
        }
    }

    /// Everything up to the end of `job`; the last one is `sk://job-finished`.
    pub fn until_end(&self, job: JobId) -> Vec<Received> {
        let job = Value::from(job.to_string());
        self.until(|(name, payload)| *name == "sk://job-finished" && payload["job"] == job)
    }

    /// Everything that comes within `time`.
    pub fn during(&self, time: Duration) -> Vec<Received> {
        let end = Instant::now() + time;
        let left = || end.saturating_duration_since(Instant::now());
        std::iter::from_fn(|| self.events.recv_timeout(left()).ok()).collect()
    }

    /// Nothing comes for `time`.
    pub fn is_silent(&self, time: Duration) -> bool {
        matches!(
            self.events.recv_timeout(time),
            Err(RecvTimeoutError::Timeout)
        )
    }
}
