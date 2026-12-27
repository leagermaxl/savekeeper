//! Commands of the backup screens (SPEC-11 §4.1, §4.14). The backup itself is
//! [`crate::jobs::backup`].

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sk_backup::{
    BackupError, BackupEstimate, BackupFormat, BackupRequest, BackupTarget, EstimateWarning,
    Passphrase, SizeEstimate, MIN_PASSPHRASE_CHARS,
};
use sk_core::config::Config;
use sk_engine::BackupJob;
use specta::Type;
use tauri::async_runtime::spawn_blocking;
use tauri::{AppHandle, Runtime, State};
use time::OffsetDateTime;

use crate::backup_result::{cause, BackupResultDto};
use crate::error::CmdError;
use crate::jobs::{self, Answer, JobId, LockedAppDto};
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
    let answer = async {
        let (backup, request) = prepare(&state, target, &options, None).await?;
        let (_, _, estimate) = estimate(backup, request).await?;
        Ok(estimate)
    };
    let estimate = state.command(answer).await;
    state.leftovers.end(ticket, estimate.as_ref().ok());
    estimate
}

/// The backup of the selection as it is now.
async fn prepare(
    state: &AppState,
    target: BackupTargetDto,
    options: &BackupOptionsDto,
    passphrase: Option<Passphrase>,
) -> Result<(BackupJob, BackupRequest), CmdError> {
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
    let mut backup = BackupJob::new(config, data.root.clone(), (*env).clone())
        .with_app_version(sk_core::version::full().to_owned());
    if let Some(passphrase) = passphrase {
        backup = backup.with_passphrase(passphrase);
    }
    let backup = (state.adjust_backup)(backup);
    let request = backup.request(report, selection, target);
    Ok((backup, request))
}

/// The arguments and their estimate.
async fn estimate(
    backup: BackupJob,
    request: BackupRequest,
) -> Result<(BackupJob, BackupRequest, BackupEstimate), CmdError> {
    // A sleeping disk or a network folder answers after seconds.
    spawn_blocking(move || {
        let estimate = backup.estimate(&request)?;
        Ok((backup, request, estimate))
    })
    .await
    .map_err(crashed)?
    .map_err(|error: BackupError| {
        CmdError::new("backup_target_unreadable").with_arg("error", cause(&error))
    })
}

/// Starts a backup of the selection. The place is checked once more: `backup_blocked` if
/// something is in the way now, `huge_file_not_confirmed` if there is a file over 50 GiB nobody
/// has confirmed. With `encrypt` it needs a passphrase, else `passphrase_required`.
#[tauri::command]
#[specta::specta]
pub async fn start_backup<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, AppState>,
    target: BackupTargetDto,
    options: BackupOptionsDto,
    passphrase: Option<String>,
) -> Result<JobId, CmdError> {
    // First of all: from here on it is never printed and is wiped after use.
    let long_enough =
        (passphrase.as_ref()).is_some_and(|it| it.chars().count() >= MIN_PASSPHRASE_CHARS);
    let passphrase = passphrase.map(Passphrase::from);
    state
        .command(async {
            if options.encrypt && !long_enough {
                return Err(CmdError::new("passphrase_required"));
            }
            // Not only at the end: the estimate would see the files of the running one.
            state.jobs.refuse_during_backup()?;
            let passphrase = passphrase.filter(|_| options.encrypt);
            let (backup, request) = prepare(&state, target, &options, passphrase).await?;
            let (backup, request, estimate) = estimate(backup, request).await?;
            if !estimate.blockers.is_empty() {
                return Err(CmdError::new("backup_blocked"));
            }
            let is_huge =
                |warning: &EstimateWarning| matches!(warning, EstimateWarning::HugeFile { .. });
            if !options.huge_file_confirmed && estimate.warnings.iter().any(is_huge) {
                return Err(CmdError::new("huge_file_not_confirmed"));
            }
            let job = jobs::backup::start(&app, backup, request)?;
            // The page asks again before it can delete anything.
            state.leftovers.end(state.leftovers.begin(), None);
            Ok(job)
        })
        .await
}

/// The programs whose files the backup `job` waits for; `None` if it does not wait.
#[tauri::command]
#[specta::specta]
pub async fn get_locked(
    state: State<'_, AppState>,
    job: JobId,
) -> Result<Option<Vec<LockedAppDto>>, CmdError> {
    Ok(state.jobs.locked(job))
}

/// The user has closed the programs: the backup reads the locked files again. If some are still
/// locked, it asks again with `sk://backup-locked`.
#[tauri::command]
#[specta::specta]
pub async fn retry_locked(state: State<'_, AppState>, job: JobId) -> Result<(), CmdError> {
    let answer = async { state.jobs.answer(job, Answer::Retry) };
    state.command(answer).await
}

/// «Finish without them»: the backup ends without the locked files.
#[tauri::command]
#[specta::specta]
pub async fn finalize_backup(state: State<'_, AppState>, job: JobId) -> Result<(), CmdError> {
    let answer = async { state.jobs.answer(job, Answer::Finish) };
    state.command(answer).await
}

/// How the backup `job` ended. `None` while it is running and after the next one has started.
#[tauri::command]
#[specta::specta]
pub async fn get_backup_result(
    state: State<'_, AppState>,
    job: JobId,
) -> Result<Option<BackupResultDto>, CmdError> {
    Ok(state.jobs.backup_result(job))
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
            // It may be the one that is being written. And while this lives, none starts.
            let deletion = state.jobs.begin_deletion()?;
            let target = path.clone();
            // It goes along: the deletion ends even if nobody waits for it any more.
            spawn_blocking(move || {
                let _deletion = deletion;
                sk_backup::remove_stale_partial(&target)
            })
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

fn crashed(error: impl std::fmt::Display) -> CmdError {
    tracing::error!(%error, "a command of the backup screen crashed");
    CmdError::new("scan_internal")
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
