//! What a restore needs of the computer. Tests replace all of it: they must not look at real
//! drives and must not start winget.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::Serialize;
use sk_core::env::{EnvError, Environment};
use sk_core::events::EventSink;
use sk_core::CancellationToken;
use sk_engine::{PreparedRestore, RestoreJob};
use sk_restore::{ApplySteps, FoundBackup, RestoreError, RestoreReport};
use sk_system::{Winget, WingetError};
use specta::Type;

/// How an installation ends.
pub type Installed = Pin<Box<dyn Future<Output = Result<RestoreReport, RestoreError>> + Send>>;

/// Installs the selected programs of a plan.
pub type Install = dyn Fn(RestoreJob, Arc<PreparedRestore>, EventSink, CancellationToken) -> Installed
    + Send
    + Sync;

/// The parts that tests replace.
#[derive(Clone)]
pub struct RestoreTools {
    /// Looks for backups on all drives; blocks.
    pub find_backups: Arc<dyn Fn() -> Vec<FoundBackup> + Send + Sync>,
    /// The computer as it is now: a drive may have been connected since the last time. Blocks.
    pub detect: Arc<dyn Fn() -> Result<Environment, EnvError> + Send + Sync>,
    /// Starts winget to see whether it works; blocks.
    pub winget: fn(&Environment) -> WingetState,
    /// Asks Windows for a Wi-Fi adapter; blocks.
    pub wifi_adapter: fn() -> Option<bool>,
    /// The last word about every job: the registry and the UAC prompt.
    pub adjust: fn(RestoreJob) -> RestoreJob,
    /// Runs winget.
    pub install: Arc<Install>,
}

/// Whether programs can be installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WingetState {
    /// winget works.
    Ready,
    /// It is not installed or does not start.
    Missing,
    /// It is too old: «App Installer» needs an update.
    Outdated,
}

impl Default for RestoreTools {
    fn default() -> Self {
        Self {
            find_backups: Arc::new(|| {
                let drives = sk_core::env::list_drives();
                sk_restore::find_backups(&drives, &CancellationToken::new())
            }),
            detect: Arc::new(Environment::detect),
            winget: |env| match Winget::find(env) {
                Ok(_) => WingetState::Ready,
                Err(WingetError::Missing) => WingetState::Missing,
                Err(WingetError::Outdated) => WingetState::Outdated,
            },
            wifi_adapter: sk_system::has_wifi_adapter,
            adjust: |job| job,
            install: Arc::new(|job, prepared, events, cancel| {
                Box::pin(async move {
                    let steps = ApplySteps {
                        programs: true,
                        ..ApplySteps::default()
                    };
                    job.apply(prepared, steps, events, cancel).await
                })
            }),
        }
    }
}
