//! The settings screen (SPEC-11 §4.1, §4.16): what it shows, and one change of the config at a
//! time.

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use serde::{Deserialize, Serialize};
use sk_core::config::{Config, ConfigError, LlmConfig, LocalLlmKind, Theme, UiLanguage};
use sk_core::env::KnownFolder;
use sk_core::model::LlmMode;
use sk_core::path::eq_ci;
use sk_llm::ApiKeyState;
use sk_scan::{check_exclude_glob, folder_exclude_glob, folder_of_exclude_glob, ExcludeGlobError};
use specta::Type;
use tauri::async_runtime::spawn_blocking;
use tauri::Url;

use crate::error::CmdError;
use crate::folders;
use crate::state::{AppState, ConfigFileState, DataDirWarning};

/// What the settings show.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct SettingsDto {
    /// The config in use.
    pub config: Arc<Config>,
    /// `scan.exclude_globs` without empty lines.
    pub excludes: Vec<ExcludeDto>,
    /// Where the key of the cloud AI is.
    pub api_key: ApiKeyState,
    /// Where `llm.local.endpoint` leads.
    pub local_endpoint: EndpointDto,
    /// Whether the config file may be changed.
    pub file: ConfigFileState,
    /// The config file.
    pub config_path: String,
    /// `savekeeper-data`.
    pub data_dir: String,
    /// The data are next to the program.
    pub portable: bool,
    /// Why settings and reports will not stay next to the program.
    pub data_dir_warning: Option<DataDirWarning>,
}

/// Where the address of an AI server leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct EndpointDto {
    /// To this computer. A wrong address counts as another one, as in a scan.
    pub is_local: bool,
    /// Over HTTPS.
    pub encrypted: bool,
}

/// One user exclusion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ExcludeDto {
    /// As it is in the config.
    pub glob: String,
    /// The folder, if it excludes just one.
    pub folder: Option<String>,
    /// `false` switches off all exclusions of the user (SPEC-03 §4.6).
    pub valid: bool,
}

/// One change on the settings screen.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "field", content = "value", rename_all = "snake_case")]
pub enum SettingChange {
    /// `ui.language`.
    Language(UiLanguage),
    /// `ui.theme`.
    Theme(Theme),
    /// Adds a folder to `scan.extra_roots`.
    AddExtraRoot(String),
    /// Removes it; the text is the one of the config.
    RemoveExtraRoot(String),
    /// Adds a folder to `scan.exclude_globs`.
    AddExcludeFolder(String),
    /// Adds a pattern to `scan.exclude_globs`.
    AddExcludeGlob(String),
    /// Removes a line of `scan.exclude_globs`.
    RemoveExclude(String),
    /// Removes a line of `scan.ignored_templates`.
    RestoreIgnored(String),
    /// `llm.mode`.
    LlmMode(LlmMode),
    /// `llm.local.kind` and `llm.local.endpoint`.
    LocalServer {
        /// What answers there.
        kind: LocalLlmKind,
        /// The address.
        endpoint: String,
    },
    /// `llm.local.model`.
    LocalModel(String),
    /// `llm.cloud.model`.
    CloudModel(String),
    /// `llm.allow_content_peek`.
    ContentPeek(bool),
    /// `llm.allow_content_peek_cloud`.
    ContentPeekCloud(bool),
    /// `llm.confirm_cloud_each_scan`.
    ConfirmCloud(bool),
    /// `games.auto_update`.
    ManifestAutoUpdate(bool),
}

impl AppState {
    /// Changes the config: the file first, then the memory. If the file cannot be written,
    /// nothing changes. Every change of the config goes through here, one after another, so
    /// that none of them is lost (SPEC-11 §4.1).
    pub async fn change_config(
        &self,
        change: impl FnOnce(&mut Config) -> Result<(), CmdError>,
    ) -> Result<(), CmdError> {
        self.config_writable()?;
        let path = self.data_dir.clone()?.config_path;
        let _one_at_a_time = self.changing_config.lock().await;
        let old = self.config();
        let mut new = Config::clone(&old);
        change(&mut new)?;
        if new == *old {
            return Ok(());
        }
        let new = Arc::new(new);
        let written = Arc::clone(&new);
        spawn_blocking(move || written.save(&path))
            .await
            .map_err(|error| error.to_string())
            .and_then(|saved| saved.map_err(reason))
            .map_err(|error| CmdError::new("config_save_failed").with_arg("error", error))?;
        *self.config.write().unwrap_or_else(PoisonError::into_inner) = new;
        Ok(())
    }

    /// Answers `config_read_only` if the file holds settings that the program could not read
    /// and would destroy.
    fn config_writable(&self) -> Result<(), CmdError> {
        match self.config_file {
            ConfigFileState::Ok | ConfigFileState::Restored { .. } => Ok(()),
            ConfigFileState::Newer | ConfigFileState::Unreadable { .. } => {
                Err(CmdError::new("config_read_only"))
            }
        }
    }
}

/// Without the English words of the program: the page has its own.
fn reason(error: ConfigError) -> String {
    match error {
        ConfigError::Io(error) => error.to_string(),
        error => error.to_string(),
    }
}

/// What the settings show now.
pub async fn current(state: &AppState) -> Result<SettingsDto, CmdError> {
    let data = state.data_dir.clone()?;
    let config = state.config();
    let cloud = config.llm.cloud.clone();
    let key_state = state.key_state;
    let api_key = spawn_blocking(move || key_state(&cloud)).await;
    Ok(SettingsDto {
        excludes: config
            .scan
            .exclude_globs
            .iter()
            .filter(|glob| !glob.trim().is_empty())
            .map(|glob| ExcludeDto::new(glob))
            .collect(),
        api_key: api_key.unwrap_or_else(|error| {
            tracing::error!(%error, "the search for the cloud key crashed");
            ApiKeyState::None
        }),
        local_endpoint: EndpointDto::new(&config.llm.local.endpoint),
        file: state.config_file.clone(),
        config_path: data.config_path.display().to_string(),
        data_dir: data.root.display().to_string(),
        portable: data.portable,
        data_dir_warning: state.data_dir_warning,
        config,
    })
}

impl EndpointDto {
    /// Asks nobody.
    pub fn new(endpoint: &str) -> Self {
        let https = |url: Url| url.scheme() == "https";
        Self {
            is_local: sk_llm::endpoint_is_local(endpoint).unwrap_or(false),
            encrypted: Url::parse(endpoint.trim()).is_ok_and(https),
        }
    }
}

impl ExcludeDto {
    fn new(glob: &str) -> Self {
        Self {
            glob: glob.to_owned(),
            folder: folder_of_exclude_glob(glob).map(|folder| folder.display().to_string()),
            valid: !matches!(check_exclude_glob(glob), Err(ExcludeGlobError::Syntax(_))),
        }
    }
}

/// Makes and saves one change.
pub async fn change(state: &AppState, change: SettingChange) -> Result<(), CmdError> {
    // Before anything slow: nothing can be changed anyway.
    state.config_writable()?;
    let SettingChange::AddExtraRoot(folder) = change else {
        return state.change_config(|config| change.apply(config)).await;
    };
    // Not under the lock: the folder may be on a computer that does not answer.
    let env = state.env().await.ok();
    let windows = env
        .as_ref()
        .and_then(|env| env.known_folder(KnownFolder::WinDir));
    let data = state.data_dir.as_ref().ok().map(|data| &*data.root);
    let closed: Vec<&Path> = windows.into_iter().chain(data).collect();
    let folder = folders::new_root(&folder, &closed).await?;
    let add = |config: &mut Config| {
        add_root(&mut config.scan.extra_roots, folder);
        Ok(())
    };
    state.change_config(add).await
}

impl SettingChange {
    /// Changes the config in memory. A line that is already there is not added again.
    fn apply(self, config: &mut Config) -> Result<(), CmdError> {
        let Config {
            ui,
            scan,
            games,
            llm,
            ..
        } = config;
        match self {
            Self::Language(language) => ui.language = language,
            Self::Theme(theme) => ui.theme = theme,
            Self::AddExtraRoot(folder) => {
                add_root(&mut scan.extra_roots, folders::absolute(&folder)?);
            }
            Self::RemoveExtraRoot(folder) => scan
                .extra_roots
                .retain(|root| root.to_string_lossy() != folder),
            Self::AddExcludeFolder(folder) => {
                let glob = folder_exclude_glob(&folders::absolute(&folder)?);
                add_exclude(&mut scan.exclude_globs, glob);
            }
            Self::AddExcludeGlob(glob) => {
                add_exclude(&mut scan.exclude_globs, checked_glob(&glob)?);
            }
            Self::RemoveExclude(glob) => scan.exclude_globs.retain(|line| *line != glob),
            Self::RestoreIgnored(template) => {
                scan.ignored_templates.retain(|line| *line != template);
            }
            Self::LlmMode(mode) => {
                // The consent was given for another receiver.
                llm.confirm_cloud_each_scan |= mode != llm.mode && is_external(llm, mode);
                llm.mode = mode;
            }
            Self::LocalServer { kind, endpoint } => set_server(llm, kind, &endpoint)?,
            Self::LocalModel(model) => llm.local.model = not_empty(&model)?,
            Self::CloudModel(model) => llm.cloud.model = not_empty(&model)?,
            Self::ContentPeek(allowed) => llm.allow_content_peek = allowed,
            Self::ContentPeekCloud(allowed) => {
                // More data will leave the computer than the user agreed to (SPEC-08 §4.8).
                llm.confirm_cloud_each_scan |= allowed && !llm.allow_content_peek_cloud;
                llm.allow_content_peek_cloud = allowed;
            }
            Self::ConfirmCloud(ask) => llm.confirm_cloud_each_scan = ask,
            Self::ManifestAutoUpdate(update) => games.auto_update = update,
        }
        Ok(())
    }
}

/// Another receiver of the data needs a new consent (SPEC-08 §4.8).
fn set_server(llm: &mut LlmConfig, kind: LocalLlmKind, endpoint: &str) -> Result<(), CmdError> {
    let endpoint = not_empty(endpoint)?;
    sk_llm::endpoint_is_local(&endpoint).map_err(|_| CmdError::new("bad_endpoint"))?;
    if llm.local.kind != kind || llm.local.endpoint != endpoint {
        llm.confirm_cloud_each_scan = true;
    }
    llm.local.kind = kind;
    llm.local.endpoint = endpoint;
    Ok(())
}

fn add_root(roots: &mut Vec<PathBuf>, folder: PathBuf) {
    if !roots.iter().any(|root| eq_ci(root, &folder)) {
        roots.push(folder);
    }
}

fn add_exclude(globs: &mut Vec<String>, glob: String) {
    let folder = folder_of_exclude_glob(&glob);
    let same = |line: &String| {
        line.trim().to_lowercase() == glob.to_lowercase()
            || folder.as_ref().is_some_and(|folder| {
                folder_of_exclude_glob(line).is_some_and(|line| eq_ci(&line, folder))
            })
    };
    if !globs.iter().any(same) {
        globs.push(glob);
    }
}

fn checked_glob(glob: &str) -> Result<String, CmdError> {
    let glob = not_empty(glob)?;
    match check_exclude_glob(&glob) {
        Ok(()) => Ok(glob),
        Err(ExcludeGlobError::Syntax(_)) => Err(CmdError::new("bad_glob")),
        Err(ExcludeGlobError::MatchesEverything) => Err(CmdError::new("glob_matches_all")),
    }
}

fn not_empty(value: &str) -> Result<String, CmdError> {
    match value.trim() {
        "" => Err(CmdError::new("empty_value")),
        value => Ok(value.to_owned()),
    }
}

/// Whether the AI of this mode gets the data outside of this computer.
fn is_external(llm: &LlmConfig, mode: LlmMode) -> bool {
    match mode {
        LlmMode::Off => false,
        LlmMode::Local => !EndpointDto::new(&llm.local.endpoint).is_local,
        LlmMode::Cloud => true,
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
