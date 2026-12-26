//! What the program holds while it runs (SPEC-11 §4.3).
//!
//! The locks are never held across an `await` or while an event is being sent. Whoever needs
//! both the report and the selection takes the report first.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use sk_core::config::{Config, ConfigWarning, DataDir, LoadedConfig};
use sk_core::env::Environment;
use sk_core::model::{FindingId, ScanReport};
use tokio::sync::OnceCell;

use crate::error::CmdError;
use crate::jobs::Jobs;

/// State shared by all commands and jobs.
pub struct AppState {
    /// Where the program writes; an error if there is no such folder.
    pub data_dir: Result<DataDir, CmdError>,
    /// The config in use. Whoever changes it replaces the `Arc`.
    pub config: RwLock<Arc<Config>>,
    /// What happened to the config file.
    #[cfg_attr(not(test), expect(dead_code, reason = "Settings, T-11-14"))]
    pub config_file: ConfigFileState,
    /// The environment for what is not a scan: every scan detects its own.
    #[expect(dead_code, reason = "`get_start_info`, T-11-04")]
    pub env: OnceCell<Arc<Environment>>,
    /// The open report.
    pub current_report: RwLock<Option<Arc<ScanReport>>>,
    /// Selected findings of the open report.
    pub selection: RwLock<BTreeSet<FindingId>>,
    /// Running jobs, and the last failed scan.
    pub jobs: Jobs,
}

/// What happened to the config file when the program started (SPEC-11 §4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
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
        Self {
            data_dir,
            config: RwLock::new(Arc::new(config)),
            config_file,
            env: OnceCell::new(),
            current_report: RwLock::default(),
            selection: RwLock::default(),
            jobs: Jobs::default(),
        }
    }

    /// The config as it is now.
    pub fn config(&self) -> Arc<Config> {
        Arc::clone(&self.config.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Shows `report` with `selection` instead of the open one. The error of the last scan
    /// goes away with it (SPEC-11 §4.1).
    pub fn open_report(&self, report: ScanReport, selection: BTreeSet<FindingId>) {
        self.jobs.forget_failed_scan();
        let mut current = self
            .current_report
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *self
            .selection
            .write()
            .unwrap_or_else(PoisonError::into_inner) = selection;
        *current = Some(Arc::new(report));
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
