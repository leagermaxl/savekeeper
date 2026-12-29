//! What the program holds while it runs (SPEC-11 §4.3).
//!
//! The locks are never held across an `await` or while an event is being sent; only
//! [`AppState::loading`] and [`AppState::changing_config`] are made for that. Whoever needs
//! several takes the report first, then the selection, then the jobs, then the journal.
//! `changing_config` comes before all of them; under it only `config` is taken, for a moment.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, PoisonError, RwLock};
use std::time::Instant;

use serde::Serialize;
use sk_core::config::{CloudLlmConfig, Config, ConfigWarning, DataDir, LoadedConfig, LocalLlmKind};
use sk_core::env::Environment;
use sk_core::model::{FindingId, LlmMode, ScanReport};
use sk_engine::BackupJob;
use sk_llm::{ApiKeyState, FallbackStore, SecretStore, LOCAL_CANDIDATES};
use specta::Type;
use tauri::async_runtime::spawn_blocking;
use tokio::sync::{Mutex, OnceCell};

use crate::closing::Closing;
use crate::error::CmdError;
use crate::explorer::{self, Explorer};
use crate::jobs::Jobs;
use crate::journal::{Journal, View};
use crate::leftovers::Leftovers;
use crate::restore::{tools::RestoreTools, Restore};
use crate::selection::{SelectionFiles, SelectionTotals};
use crate::taskbar::Taskbar;

/// Where the cloud key of a config is looked for.
pub type Secrets = fn(&CloudLlmConfig) -> Box<dyn SecretStore>;

/// Which key a scan with this config would use.
pub type KeyState = fn(&CloudLlmConfig) -> ApiKeyState;

/// Unknown folders of a report as an AI would get them, [`sk_engine::preview_items`].
pub type PreviewItems = fn(&ScanReport, &Config, LlmMode) -> Vec<serde_json::Value>;

/// State shared by all commands and jobs.
pub struct AppState {
    /// Where the program writes; an error if there is no such folder.
    pub data_dir: Result<DataDir, CmdError>,
    /// The folder of the program, where its licenses are.
    pub program_dir: Option<PathBuf>,
    /// What is wrong with the folder of the program.
    pub data_dir_warning: Option<DataDirWarning>,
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
    /// Where an AI server on this computer is looked for; tests must not find a real one.
    pub llm_candidates: Vec<(LocalLlmKind, String)>,
    /// What the AI would see; tests replace it, it reads the profile of the user.
    pub preview_items: PreviewItems,
    /// The programs running now; tests replace it.
    pub running_processes: fn() -> Vec<String>,
    /// The last word about every backup; tests replace the registry and the UAC prompt.
    pub adjust_backup: fn(BackupJob) -> BackupJob,
    /// Shows files of the program; tests replace it.
    pub explorer: Explorer,
    /// What a restore needs of the computer; tests replace it.
    pub restore_tools: RestoreTools,
    /// The backup that is being restored.
    pub restore: Restore,
    /// The environment for what is not a scan: every scan detects its own. See
    /// [`AppState::env`].
    pub env: OnceCell<Arc<Environment>>,
    /// The open report.
    pub current_report: RwLock<Option<Arc<ScanReport>>>,
    /// Selected findings of the open report.
    pub selection: RwLock<BTreeSet<FindingId>>,
    /// Where the selections are saved.
    pub selection_files: SelectionFiles,
    /// Unfinished backups the page may delete.
    pub leftovers: Leftovers,
    /// Held while a saved scan is being opened or the open report is being changed: one at a
    /// time.
    pub loading: Mutex<()>,
    /// Running jobs, the last failed scan and the last backup.
    pub jobs: Jobs,
    /// Messages of backups, commands and of the scan that has no report (SPEC-11 §4.17).
    pub journal: Journal,
    /// The question about closing the window.
    pub closing: Closing,
    /// What the taskbar icon shows.
    pub taskbar: Taskbar,
}

/// What was open when the reading of a saved scan began. See [`AppState::open_saved`].
pub struct Before {
    /// The open report.
    pub report: Option<Arc<ScanReport>>,
    /// Number of scans started so far.
    scans: u64,
}

/// What is wrong with the folder of the program (SPEC-11 §4.15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DataDirWarning {
    /// The program was started from inside a ZIP file.
    InsideZip,
    /// The folder is read-only.
    NotWritable,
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
        Self {
            data_dir_warning: data_dir_warning(inside_zip(), &data_dir),
            ..Self::new(data_dir, config)
        }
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
            program_dir: program_dir(),
            data_dir_warning: None,
            config: RwLock::new(Arc::new(config)),
            changing_config: Mutex::default(),
            config_file,
            secrets: |cloud| Box::new(FallbackStore::for_cloud(cloud)),
            key_state: sk_llm::api_key_state,
            llm_candidates: LOCAL_CANDIDATES
                .map(|(kind, endpoint)| (kind, endpoint.to_owned()))
                .into(),
            preview_items: sk_engine::preview_items,
            running_processes: sk_core::env::running_processes,
            adjust_backup: |backup| backup,
            explorer: explorer::system(),
            restore_tools: RestoreTools::default(),
            restore: Restore::default(),
            env: OnceCell::new(),
            current_report: RwLock::default(),
            selection: RwLock::default(),
            selection_files: SelectionFiles::new(scans),
            leftovers: Leftovers::default(),
            loading: Mutex::default(),
            jobs: Jobs::default(),
            journal: Journal::default(),
            closing: Closing::default(),
            taskbar: Taskbar::default(),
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
        read: impl FnOnce(&Arc<ScanReport>, &BTreeSet<FindingId>) -> T,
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

/// The data folder next to the program or in `%LOCALAPPDATA%` (SPEC-01 §4.8.1). Looked for
/// once: the log, the config and the scans stay together even if the folder of the program
/// stops being writable.
pub fn data_dir() -> Result<DataDir, CmdError> {
    static FOUND: OnceLock<Result<DataDir, CmdError>> = OnceLock::new();
    FOUND.get_or_init(find_data_dir).clone()
}

fn find_data_dir() -> Result<DataDir, CmdError> {
    let failed = |error: String| CmdError::new("no_data_dir").with_arg("error", error);
    let exe = std::env::current_exe().map_err(|error| failed(error.to_string()))?;
    let exe_dir = exe
        .parent()
        .ok_or_else(|| failed("the program path has no parent folder".to_owned()))?;
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    DataDir::locate(exe_dir, local_app_data.as_deref(), &std::env::temp_dir())
        .map_err(|error| failed(error.to_string()))
}

fn program_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

/// The program was started from inside a ZIP file.
fn inside_zip() -> bool {
    program_dir().is_some_and(|dir| DataDir::is_inside_zip(&dir, &std::env::temp_dir()))
}

/// SPEC-14 §5. Without a data folder only the ZIP file is worth a warning: then nothing is
/// kept in the Windows profile either.
fn data_dir_warning(
    inside_zip: bool,
    data_dir: &Result<DataDir, CmdError>,
) -> Option<DataDirWarning> {
    if inside_zip {
        return Some(DataDirWarning::InsideZip);
    }
    let in_profile = data_dir.as_ref().is_ok_and(|data| !data.portable);
    in_profile.then_some(DataDirWarning::NotWritable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warning_about_the_folder_of_the_program() {
        let data = |portable| {
            Ok(DataDir {
                root: "data".into(),
                config_path: "config.json".into(),
                portable,
            })
        };
        let none = Err(CmdError::new("no_data_dir"));
        for (inside_zip, data_dir, warning) in [
            (false, data(true), None),
            (false, data(false), Some(DataDirWarning::NotWritable)),
            (false, none.clone(), None),
            (true, data(false), Some(DataDirWarning::InsideZip)),
            (true, none, Some(DataDirWarning::InsideZip)),
        ] {
            assert_eq!(data_dir_warning(inside_zip, &data_dir), warning);
        }
    }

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
