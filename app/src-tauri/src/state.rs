//! What the program holds while it runs (SPEC-11 §4.3).
//!
//! The locks are never held across an `await` or while an event is being sent; only
//! [`AppState::loading`] and [`AppState::changing_config`] are made for that. Whoever needs
//! several takes the report first, then the selection, then the jobs, then the journal.
//! `changing_config` comes before all of them; under it only `config` is taken, for a moment.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Instant;

use serde::Serialize;
use sk_core::config::{CloudLlmConfig, Config, ConfigWarning, DataDir, LoadedConfig};
use sk_core::env::Environment;
use sk_core::model::{FindingId, ScanReport};
use sk_llm::{ApiKeyState, FallbackStore, SecretStore};
use specta::Type;
use tauri::async_runtime::spawn_blocking;
use tokio::sync::{Mutex, OnceCell};

use crate::error::CmdError;
use crate::explorer::{self, Explorer};
use crate::jobs::Jobs;
use crate::journal::{Journal, View};
use crate::selection::{SelectionFiles, SelectionTotals};

/// Where the cloud key of a config is looked for.
pub type Secrets = fn(&CloudLlmConfig) -> Box<dyn SecretStore>;

/// Which key a scan with this config would use.
pub type KeyState = fn(&CloudLlmConfig) -> ApiKeyState;

/// State shared by all commands and jobs.
pub struct AppState {
    /// Where the program writes; an error if there is no such folder.
    pub data_dir: Result<DataDir, CmdError>,
    /// The config in use. Only [`AppState::change_config`] replaces it.
    pub config: RwLock<Arc<Config>>,
    /// Held while the config is being changed and saved: one change at a time.
    pub changing_config: Mutex<()>,
    /// What happened to the config file.
    pub config_file: ConfigFileState,
    /// The key of the cloud AI; tests replace the Credential Manager of the real user.
    pub secrets: Secrets,
    /// Where that key is kept; replaced together with `secrets`.
    pub key_state: KeyState,
    /// Shows files of the program; tests replace it.
    pub explorer: Explorer,
    /// The environment for what is not a scan: every scan detects its own. See
    /// [`AppState::env`].
    pub env: OnceCell<Arc<Environment>>,
    /// The open report.
    pub current_report: RwLock<Option<Arc<ScanReport>>>,
    /// Selected findings of the open report.
    pub selection: RwLock<BTreeSet<FindingId>>,
    /// Where the selections are saved.
    pub selection_files: SelectionFiles,
    /// Held while a saved scan is being opened: one at a time.
    pub loading: Mutex<()>,
    /// Running jobs, and the last failed scan.
    pub jobs: Jobs,
    /// Messages of backups, commands and of the scan that has no report (SPEC-11 §4.17).
    pub journal: Journal,
}

/// What was open when the reading of a saved scan began. See [`AppState::open_saved`].
pub struct Before {
    /// The open report.
    pub report: Option<Arc<ScanReport>>,
    /// Number of scans started so far.
    scans: u64,
}

/// What happened to the config file when the program started (SPEC-11 §4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConfigFileState {
    /// It is in use.
    Ok,
    /// It was broken and was replaced by defaults.
    Restored {
        /// Where the broken file is.
        backup: Option<String>,
    },
    /// It belongs to a newer version of the program and must not be written.
    Newer,
    /// It could not be read and must not be written.
    Unreadable {
        /// Why.
        error: String,
    },
}

impl AppState {
    /// The state of the real program.
    pub fn load() -> Self {
        let data_dir = data_dir();
        let config = data_dir
            .as_ref()
            .ok()
            .map(|data| Config::load_or_default(&data.config_path));
        Self::new(data_dir, config)
    }

    /// The state with the data in `data_dir`; `config` is `None` if it has no file.
    pub fn new(data_dir: Result<DataDir, CmdError>, config: Option<LoadedConfig>) -> Self {
        let (config, config_file) = match config {
            Some(loaded) => {
                let state = ConfigFileState::new(&loaded.warnings);
                (loaded.config, state)
            }
            None => (Config::default(), ConfigFileState::Ok),
        };
        let scans = data_dir.as_ref().ok().map(DataDir::scans);
        Self {
            data_dir,
            config: RwLock::new(Arc::new(config)),
            changing_config: Mutex::default(),
            config_file,
            secrets: |cloud| Box::new(FallbackStore::for_cloud(cloud)),
            key_state: sk_llm::api_key_state,
            explorer: explorer::system(),
            env: OnceCell::new(),
            current_report: RwLock::default(),
            selection: RwLock::default(),
            selection_files: SelectionFiles::new(scans),
            loading: Mutex::default(),
            jobs: Jobs::default(),
            journal: Journal::default(),
        }
    }

    /// The body of a command. An unexpected error gets into the Journal, with its text only:
    /// the arguments of a command may hold a password (SPEC-11 §4.1).
    pub async fn command<T>(
        &self,
        body: impl Future<Output = Result<T, CmdError>>,
    ) -> Result<T, CmdError> {
        body.await.map_err(|error| self.journal.record(error))
    }

    /// What the Journal shows now.
    pub fn journal_view(&self) -> View {
        // The guard stays: what the journal says about the report belongs to this one.
        let report = self
            .current_report
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let scan = self.jobs.scan_progress(Instant::now());
        self.journal.view(report.clone(), scan)
    }

    /// Forgets the failed scan with its messages: the open report counts again.
    pub fn forget_failed_scan(&self) {
        self.jobs.forget_failed_scan();
        self.journal.scan_forgotten();
    }

    /// The config as it is now.
    pub fn config(&self) -> Arc<Config> {
        Arc::clone(&self.config.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// The computer and the user, detected at the first call. After a failure the next call
    /// tries again.
    pub async fn env(&self) -> Result<Arc<Environment>, CmdError> {
        let detect = || async {
            let error = match spawn_blocking(Environment::detect).await {
                Ok(Ok(env)) => return Ok(Arc::new(env)),
                Ok(Err(error)) => error.to_string(),
                Err(error) => error.to_string(),
            };
            tracing::error!(%error, "the environment is not known");
            Err(CmdError::new("scan_environment"))
        };
        self.env.get_or_try_init(detect).await.cloned()
    }

    /// Whose scans may be opened (SPEC-02 §3.3). `None` if that is not known: then there are
    /// none.
    pub async fn owner(&self) -> Option<String> {
        self.env().await.ok()?.owner_tag()
    }

    /// The open report.
    pub fn report(&self) -> Option<Arc<ScanReport>> {
        self.current_report
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Reads the open report and its selection, or answers `no_report`.
    pub fn with_selection<T>(
        &self,
        read: impl FnOnce(&ScanReport, &BTreeSet<FindingId>) -> T,
    ) -> Result<T, CmdError> {
        // The guard stays: until the end the selection belongs to this report.
        let report = self
            .current_report
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let report = report.as_ref().ok_or_else(|| CmdError::new("no_report"))?;
        let selection = self
            .selection
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        Ok(read(report, &selection))
    }

    /// Changes the selection of the open report, or answers `no_report`. It is saved a moment
    /// later.
    pub fn change_selection(
        &self,
        change: impl FnOnce(&ScanReport, &mut BTreeSet<FindingId>),
    ) -> Result<SelectionTotals, CmdError> {
        let report = self
            .current_report
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let report = report.as_ref().ok_or_else(|| CmdError::new("no_report"))?;
        let mut selection = self
            .selection
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        change(report, &mut selection);
        // Under the lock: the files get the changes in the order in which they were made.
        self.selection_files
            .changed(report.scan_id, selection.clone());
        Ok(SelectionTotals::of(report, &selection))
    }

    /// Shows `report` with `selection` instead of the open one. The error of the last scan
    /// goes away with it (SPEC-11 §4.1).
    pub fn open_report(&self, report: ScanReport, selection: BTreeSet<FindingId>) {
        self.forget_failed_scan();
        let mut current = self
            .current_report
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *self
            .selection
            .write()
            .unwrap_or_else(PoisonError::into_inner) = selection;
        *current = Some(Arc::new(report));
        self.journal.report_opened(false);
    }

    /// To be called before a saved scan is read, or answers `busy` while a scan is running.
    pub fn before_reading(&self) -> Result<Before, CmdError> {
        let scans = self.jobs.scans()?;
        let report = self.report();
        Ok(Before { report, scans })
    }

    /// [`AppState::open_report`] with what was read from the disk since `before`. Answers
    /// `busy` and changes nothing if a scan has started or another report has been opened
    /// meanwhile: a backup must not run with a selection that the user does not see
    /// (SPEC-11 §4.1).
    pub fn open_saved(
        &self,
        report: ScanReport,
        selection: BTreeSet<FindingId>,
        before: &Before,
    ) -> Result<(), CmdError> {
        let mut current = self
            .current_report
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if current.as_ref().map(Arc::as_ptr) != before.report.as_ref().map(Arc::as_ptr) {
            return Err(CmdError::new("busy"));
        }
        let mut current_selection = self
            .selection
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        self.jobs.open_after_scans(before.scans, || {
            *current_selection = selection;
            *current = Some(Arc::new(report));
            self.journal.report_opened(true);
        })
    }
}

impl ConfigFileState {
    /// SPEC-11 §4.3.
    fn new(warnings: &[ConfigWarning]) -> Self {
        warnings
            .iter()
            .find_map(|warning| match warning {
                ConfigWarning::NewerSchema(_) => Some(Self::Newer),
                ConfigWarning::Corrupt {
                    backup: Some(backup),
                    ..
                } => Some(Self::Restored {
                    backup: Some(backup.display().to_string()),
                }),
                ConfigWarning::Corrupt {
                    backup: None,
                    error,
                } => Some(Self::Unreadable {
                    error: error.clone(),
                }),
                _ => None,
            })
            .unwrap_or(Self::Ok)
    }
}

/// The data folder next to the program or in `%LOCALAPPDATA%` (SPEC-01 §4.8.1).
pub fn data_dir() -> Result<DataDir, CmdError> {
    let failed = |error: String| CmdError::new("no_data_dir").with_arg("error", error);
    let exe = std::env::current_exe().map_err(|error| failed(error.to_string()))?;
    let exe_dir = exe
        .parent()
        .ok_or_else(|| failed("the program path has no parent folder".to_owned()))?;
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    DataDir::locate(exe_dir, local_app_data.as_deref()).map_err(|error| failed(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_of_the_config_file() {
        let corrupt = |backup: Option<&str>| ConfigWarning::Corrupt {
            backup: backup.map(PathBuf::from),
            error: "bad".to_owned(),
        };
        for (warnings, state) in [
            (vec![], ConfigFileState::Ok),
            (vec![ConfigWarning::Created], ConfigFileState::Ok),
            (
                vec![
                    ConfigWarning::UnknownField("x".to_owned()),
                    ConfigWarning::Migrated { from: 1, to: 2 },
                ],
                ConfigFileState::Ok,
            ),
            (vec![ConfigWarning::NewerSchema(9)], ConfigFileState::Newer),
            (
                vec![corrupt(Some("c.bak"))],
                ConfigFileState::Restored {
                    backup: Some("c.bak".to_owned()),
                },
            ),
            (
                vec![corrupt(None)],
                ConfigFileState::Unreadable {
                    error: "bad".to_owned(),
                },
            ),
        ] {
            let loaded = LoadedConfig {
                config: Config::default(),
                warnings,
            };
            let app = AppState::new(Err(CmdError::new("no_data_dir")), Some(loaded));
            assert_eq!(app.config_file, state);
        }
    }
}
