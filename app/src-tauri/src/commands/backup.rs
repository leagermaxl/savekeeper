//! Commands of the backup screens (SPEC-11 §4.1, §4.14). Nothing here writes a backup.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sk_backup::{BackupError, BackupEstimate, BackupFormat, BackupTarget, SizeEstimate};
use sk_core::config::Config;
use sk_engine::BackupJob;
use specta::Type;
use tauri::async_runtime::spawn_blocking;
use tauri::State;
use time::OffsetDateTime;

use crate::error::CmdError;
use crate::state::AppState;

/// Where the backup is written.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
pub struct BackupTargetDto {
    /// An absolute path: the root of a drive or a folder the user has picked.
    pub parent_dir: String,
    /// Without an extension.
    pub name: String,
}

/// How the backup is written. They win over the config, which only fills in the screen.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Type)]
pub struct BackupOptionsDto {
    /// ZIP or folder.
    pub format: BackupFormat,
    /// With a passphrase. The estimate does not need the passphrase itself.
    pub encrypt: bool,
    /// The user wants the files over 50 GiB too. Only the start of a backup looks at it.
    pub huge_file_confirmed: bool,
}

impl BackupOptionsDto {
    /// `config` with these options.
    fn config(&self, config: &Config) -> Config {
        let mut config = config.clone();
        config.backup.format = self.format;
        config.backup.encrypt = self.encrypt;
        config
    }
}

/// A running program whose data is selected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct RunningAppDto {
    /// Name of the program.
    pub name: String,
    /// Its selected findings.
    pub findings: u32,
}

/// The name of a new backup (SPEC-10 FR-10-14), in local time.
#[tauri::command]
#[specta::specta]
pub async fn default_backup_name(state: State<'_, AppState>) -> Result<String, CmdError> {
    state
        .command(async {
            let env = state.env().await?;
            let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
            Ok(sk_backup::default_backup_name(&env.machine_name, now))
        })
        .await
}

/// Size of a backup of the selection, before there is a target.
#[tauri::command]
#[specta::specta]
pub async fn estimate_size(
    state: State<'_, AppState>,
    options: BackupOptionsDto,
) -> Result<SizeEstimate, CmdError> {
    state
        .command(async {
            let level = state.config().backup.compression_level;
            state.with_selection(|report, selection| {
                sk_backup::estimate_size(report, selection, options.format, level, options.encrypt)
            })
        })
        .await
}

/// Whether the selection can be saved to `target`. Of the target folder it only learns whether
/// it is writable (SPEC-10 §4.6). A folder that cannot be read is an error, a missing one a
/// blocker.
#[tauri::command]
#[specta::specta]
pub async fn estimate_backup(
    state: State<'_, AppState>,
    target: BackupTargetDto,
    options: BackupOptionsDto,
) -> Result<BackupEstimate, CmdError> {
    let ticket = state.leftovers.begin();
    let estimate = state.command(estimate(&state, target, &options)).await;
    state.leftovers.end(ticket, estimate.as_ref().ok());
    estimate
}

async fn estimate(
    state: &AppState,
    target: BackupTargetDto,
    options: &BackupOptionsDto,
) -> Result<BackupEstimate, CmdError> {
    let parent_dir = PathBuf::from(target.parent_dir);
    if !parent_dir.is_absolute() {
        return Err(CmdError::new("folder_unreadable"));
    }
    let target = BackupTarget {
        parent_dir,
        name: target.name,
    };
    let data = state.data_dir.as_ref().map_err(CmdError::clone)?;
    let (report, selection) =
        state.with_selection(|report, selection| (Arc::clone(report), selection.clone()))?;
    let env = state.env().await?;
    let config = Arc::new(options.config(&state.config()));
    let job = BackupJob::new(config, data.root.clone(), (*env).clone());
    // A sleeping disk or a network folder answers after seconds.
    spawn_blocking(move || job.estimate(&job.request(report, selection, target)))
        .await
        .map_err(crashed)?
        .map_err(|error| CmdError::new("backup_target_unreadable").with_arg("error", cause(&error)))
}

/// Selected programs that are running now, by name (SPEC-11 FR-11-23).
#[tauri::command]
#[specta::specta]
pub async fn get_running_apps(state: State<'_, AppState>) -> Result<Vec<RunningAppDto>, CmdError> {
    state
        .command(async {
            let running = spawn_blocking(state.running_processes)
                .await
                .map_err(crashed)?;
            let apps = state.with_selection(|report, selection| {
                let mut apps = BTreeMap::<String, u32>::new();
                let selected = report.findings.iter().filter(|f| selection.contains(&f.id));
                for app in selected.filter_map(|finding| finding.app.as_ref()) {
                    if app.process_names.iter().any(|name| running.contains(name)) {
                        *apps.entry(app.name.clone()).or_default() += 1;
                    }
                }
                apps
            })?;
            let dto = |(name, findings)| RunningAppDto { name, findings };
            Ok(apps.into_iter().map(dto).collect())
        })
        .await
}

/// Deletes an unfinished backup that the last [`estimate_backup`] has found; the user has
/// confirmed it. `sk-backup` checks once more that it is one.
#[tauri::command]
#[specta::specta]
pub async fn delete_stale_partial(
    state: State<'_, AppState>,
    path: String,
) -> Result<(), CmdError> {
    state
        .command(async {
            let unknown = || CmdError::new("unknown_partial");
            let path = state.leftovers.find(&path).ok_or_else(unknown)?;
            // It may be the one that is being written.
            state.jobs.refuse_during_backup()?;
            let target = path.clone();
            spawn_blocking(move || sk_backup::remove_stale_partial(&target))
                .await
                .map_err(crashed)?
                .map_err(|error| match error {
                    // It is gone, or something else has got into it since.
                    BackupError::NotStalePartial { .. } => unknown(),
                    error => CmdError::new("partial_not_deleted").with_arg("error", cause(&error)),
                })?;
            state.leftovers.forget(&path);
            Ok(())
        })
        .await
}

/// What the system says, without the paths: the page shows them itself.
fn cause(error: &BackupError) -> String {
    std::error::Error::source(error).map_or_else(|| error.to_string(), ToString::to_string)
}

fn crashed(error: impl std::fmt::Display) -> CmdError {
    tracing::error!(%error, "a command of the backup screen crashed");
    CmdError::new("scan_internal")
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
