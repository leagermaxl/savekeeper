//! Makes the plan of step 2 (SPEC-13 §4.7).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, Prefix};
use std::sync::Arc;

use sk_backup::{BackupManifest, ExportStatus, FindingStatus, ManifestFinding, ManifestTarget};
use sk_core::env::Environment;
use sk_core::model::FindingId;
use sk_engine::{PreparedRestore, RestoreJob};
use sk_restore::{
    BlockReason, ConflictKind, OpenedBackup, PlanActionsSummary, PlanOptions, PlanStatus,
    PlanWarning, PlannedFinding, ProgramsPlan, UnresolvedReason, UnsavedReason,
};
use tauri::async_runtime::spawn_blocking;

use super::dto::shown;
use super::errors::{crashed, failed};
use super::options::RestoreOptionsDto;
use super::plan_dto::*;
use super::tools::{RestoreTools, WingetState};
use super::Planned;
use crate::error::CmdError;
use crate::jobs::JobKind;
use crate::state::AppState;

/// What only the computer knows.
#[derive(Debug, Clone, Copy)]
struct Computer {
    winget: Option<WingetState>,
    wifi_adapter: Option<bool>,
}

/// Plans the open backup with `options` and keeps the plan. A newer call, an installation or
/// the end of the restore answers this one with `cancelled`.
///
/// It only reads, so a scan or a backup may start meanwhile.
pub async fn plan(
    state: &AppState,
    options: RestoreOptionsDto,
) -> Result<RestorePlanDto, CmdError> {
    state.jobs.refuse(JobKind::RestorePrograms)?;
    let picked = options.picked()?;
    let ticket = state.restore.begin_plan()?;
    let backup = Arc::clone(&ticket.backup);
    let (job, env) = job(state).await?;
    let known = async { spawn_blocking(ask_computer(state, &backup, env.clone())).await };
    let plans = async {
        let cancel = ticket.cancel.child_token();
        let all = options.plan_options(picked, &backup.manifest, &env, cancel);
        let planned = |selection| {
            let options = PlanOptions {
                selection,
                ..all.clone()
            };
            job.plan(Arc::clone(&backup), options)
        };
        // Two entries of the backup may have one place, so what happens to a file depends on
        // what else is selected. The page still shows the other findings.
        let selection = options.selection(&backup.manifest);
        let is_all = selection.is_none();
        let selected = Arc::new(planned(selection).await?);
        let all = match is_all {
            true => Arc::clone(&selected),
            false => Arc::new(planned(None).await?),
        };
        Ok(Planned { selected, all })
    };
    let (known, planned) = tokio::join!(known, plans);
    let planned = Arc::new(planned.map_err(|error| {
        tracing::warn!(%error, "the backup was not planned");
        failed(&error)
    })?);
    let known = known.map_err(crashed)?;
    let dto = {
        let (planned, options) = (Arc::clone(&planned), options.clone());
        spawn_blocking(move || to_dto(&planned, &options, known))
    };
    let dto = dto.await.map_err(crashed)?;
    state.restore.end_plan(&ticket, planned, options)?;
    Ok(dto)
}

/// A job for this computer as it is now, and what it knows about the computer.
pub async fn job(state: &AppState) -> Result<(RestoreJob, Environment), CmdError> {
    let data = state.data_dir.as_ref().map_err(CmdError::clone)?;
    let detect = Arc::clone(&state.restore_tools.detect);
    let env = spawn_blocking(move || detect()).await.map_err(crashed)?;
    let env = env.map_err(|error| {
        tracing::error!(%error, "the environment is not known");
        CmdError::new("scan_environment")
    })?;
    let job = RestoreJob::new(data.root.clone(), env.clone());
    let job = job.with_processes(state.running_processes);
    Ok(((state.restore_tools.adjust)(job), env))
}

/// Looks for winget and a Wi-Fi adapter, if the backup has something for them.
fn ask_computer(
    state: &AppState,
    backup: &OpenedBackup,
    env: Environment,
) -> impl FnOnce() -> Computer + Send + 'static {
    let RestoreTools {
        winget,
        wifi_adapter,
        ..
    } = state.restore_tools.clone();
    let has = |exporter: &str| {
        let mut exports = backup.manifest.exports.iter();
        exports.any(|export| export.exporter_id == exporter && !export.files.is_empty())
    };
    let (has_programs, has_wifi) = (has("winget"), has("wifi"));
    move || Computer {
        winget: has_programs.then(|| winget(&env)),
        wifi_adapter: has_wifi.then(wifi_adapter).flatten(),
    }
}

fn to_dto(planned: &Planned, options: &RestoreOptionsDto, known: Computer) -> RestorePlanDto {
    let plan = &planned.selected.plan;
    let backup = planned.selected.backup();
    let manifest = &backup.manifest;
    let findings = findings(planned, options);
    RestorePlanDto {
        totals: totals(&findings, &planned.selected),
        findings,
        programs: plan
            .programs
            .as_ref()
            .map(|programs| to_programs(programs, known)),
        wifi: (!plan.wifi.is_empty()).then(|| RestoreWifiDto {
            networks: plan
                .wifi
                .iter()
                .map(|wifi| RestoreNetworkDto {
                    name: wifi.network.as_ref().unwrap_or(&wifi.name).clone(),
                    exists: wifi.exists,
                    damaged: wifi.network.is_none(),
                })
                .collect(),
            adapter: known.wifi_adapter,
        }),
        drivers: plan.drivers.as_ref().map(|drivers| RestoreDriversDto {
            packages: drivers.packages,
            bytes: drivers.files.bytes,
        }),
        unsaved: plan
            .unsaved
            .iter()
            .map(|export| RestoreUnsavedDto {
                exporter_id: export.exporter_id.clone(),
                reason: export.reason.into(),
            })
            .collect(),
        by_hand: by_hand(manifest),
        warnings: plan.warnings.iter().cloned().map(Into::into).collect(),
    }
}

/// The rows of the tree.
fn findings(planned: &Planned, options: &RestoreOptionsDto) -> Vec<RestoreFindingDto> {
    let manifest = &planned.selected.backup().manifest;
    let mut saved = HashMap::<&FindingId, &ManifestFinding>::new();
    for finding in &manifest.findings {
        // Of two with one identifier the plan takes the first one too.
        saved.entry(&finding.id).or_insert(finding);
    }
    let (selected, all) = (&planned.selected.plan, &planned.all.plan);
    let of_selected: HashMap<_, _> = selected.findings.iter().map(|f| (&f.id, f)).collect();
    let rows = all.findings.iter().filter_map(|finding| {
        let saved = saved.get(&finding.id)?;
        if matches!(saved.target, ManifestTarget::SystemExport { .. }) {
            return None;
        }
        let planned = of_selected.get(&finding.id).copied();
        Some(row(saved, planned.unwrap_or(finding), options))
    });
    rows.collect()
}

fn row(
    saved: &ManifestFinding,
    planned: &PlannedFinding,
    options: &RestoreOptionsDto,
) -> RestoreFindingDto {
    let actions = &planned.actions;
    let has_files = actions.written().files + actions.skip.files + actions.identical.files > 0;
    let restorable = match (&planned.status, &planned.registry) {
        (PlanStatus::Ready, registry) => has_files || registry.is_some(),
        // The other files go back, but a damaged registry file is of no use.
        (PlanStatus::Corrupted, None) => has_files,
        _ => false,
    };
    RestoreFindingDto {
        id: planned.id.clone(),
        title: planned.title.clone(),
        category: planned.category,
        app: saved.app.as_ref().map(|app| app.name.clone()),
        size: match saved.stats {
            Some(stats) => stats.total_bytes,
            None => saved.size.unwrap_or_default(),
        },
        saved: saved.status,
        status: (&planned.status).into(),
        restorable,
        selected: restorable && !options.excluded.contains(&planned.id),
        target: planned.target_root.as_deref().map(shown),
        suggested: planned.suggested_root.as_deref().map(shown),
        is_registry: matches!(saved.target, ManifestTarget::Registry { .. }),
        registry: (planned.registry.as_ref()).map(|registry| RestoreRegistryDto {
            key: registry.key.clone(),
            exists: registry.exists,
        }),
        strategy: planned.strategy.into(),
        actions: actions.into(),
        conflicts: different(planned),
    }
}

/// Conflicts without the identical files. The plan lists the different ones first and at most
/// [`PlannedFinding::SHOWN`]; with more, the actions tell the number.
fn different(planned: &PlannedFinding) -> u32 {
    let different = |kind| kind != ConflictKind::Identical;
    let listed = planned.conflicts.iter().filter(|it| different(it.kind));
    let mut number = listed.count() as u64;
    if number >= PlannedFinding::SHOWN as u64 {
        let actions = &planned.actions;
        // Nearly the same: a file that shares its place with another one of the backup is
        // renamed without a conflict.
        let all = actions.overwrite.files + actions.rename.files + actions.skip.files;
        number = number.max(all);
    }
    u32::try_from(number).unwrap_or(u32::MAX)
}

fn totals(findings: &[RestoreFindingDto], selected: &PreparedRestore) -> RestoreTotalsDto {
    let mut totals = RestoreTotalsDto::default();
    let mut replacing = BTreeSet::new();
    for finding in findings.iter().filter(|finding| finding.selected) {
        let RestoreActionsDto {
            create,
            overwrite,
            rename,
            ..
        } = finding.actions;
        let files = create.files + overwrite.files + rename.files;
        totals.findings += u32::from(files > 0 || finding.registry.is_some());
        totals.files += files;
        for count in [create, overwrite, rename] {
            totals.bytes = totals.bytes.saturating_add(count.bytes);
        }
        if overwrite.files > 0 {
            totals.replaced += overwrite.files;
            replacing.insert(&finding.id);
        }
    }
    let roots = selected.plan.findings.iter();
    let roots = roots.filter(|finding| replacing.contains(&finding.id));
    // Many findings are in few folders.
    let roots: HashSet<&Path> = roots.filter_map(|it| it.target_root.as_deref()).collect();
    let folders: BTreeSet<String> = roots
        .into_iter()
        .filter_map(|root| {
            let folder = sk_restore::old_files_folder(root, selected.env());
            // It went away since the plan was made.
            folder.ok().map(|folder| shown(&folder))
        })
        .collect();
    totals.old_files = folders.into_iter().collect();
    totals
}

fn to_programs(programs: &ProgramsPlan, known: Computer) -> RestoreProgramsDto {
    RestoreProgramsDto {
        packages: programs
            .packages
            .iter()
            .map(|program| RestorePackageDto {
                id: program.package.as_str().to_owned(),
                installed: program.installed,
            })
            .collect(),
        manual: programs
            .manual
            .iter()
            .map(|program| ManualProgramDto {
                name: program.name.clone(),
                publisher: program.publisher.clone(),
                version: program.version.clone(),
            })
            .collect(),
        damaged: programs.damaged.iter().any(|list| list.has_packages),
        manual_damaged: programs.damaged.iter().any(|list| !list.has_packages),
        winget: known.winget.filter(|_| !programs.packages.is_empty()),
    }
}

/// The exports that no step restores.
fn by_hand(manifest: &BackupManifest) -> Vec<RestoreByHandDto> {
    let findings = manifest.findings.iter();
    findings
        .filter_map(|finding| match &finding.target {
            ManifestTarget::SystemExport { exporter_id, .. } => match exporter_id.as_str() {
                "winget" | "programs" | "wifi" | "drivers" => None,
                exporter => Some((finding, exporter)),
            },
            _ => None,
        })
        .map(|(finding, exporter)| {
            let mut exports = manifest.exports.iter();
            let export = exports.find(|export| export.finding_id == finding.id);
            let has_files = export.is_some_and(|export| !export.files.is_empty());
            let problem = match export.map(|export| export.status) {
                Some(ExportStatus::Failed) => Some(RestoreUnsavedReason::Failed),
                Some(ExportStatus::ElevationDenied) => Some(RestoreUnsavedReason::ElevationDenied),
                Some(ExportStatus::Unavailable) => Some(RestoreUnsavedReason::Unavailable),
                Some(ExportStatus::Complete)
                    if has_files && finding.status == FindingStatus::Complete =>
                {
                    None
                }
                Some(ExportStatus::Complete) | None => Some(RestoreUnsavedReason::Incomplete),
            };
            RestoreByHandDto {
                title: finding.title.clone(),
                folder: has_files.then(|| format!("system/{exporter}")),
                problem,
            }
        })
        .collect()
}

impl From<&PlanStatus> for RestoreStatusDto {
    fn from(status: &PlanStatus) -> Self {
        match status {
            PlanStatus::Ready => Self::Ready,
            PlanStatus::Corrupted => Self::Corrupted,
            PlanStatus::Unresolved { reason } => Self::Unresolved {
                reason: match reason {
                    UnresolvedReason::ProgramMissing { app } => {
                        RestoreUnresolvedDto::ProgramMissing { app: app.clone() }
                    }
                    UnresolvedReason::DriveMissing { letter } => {
                        RestoreUnresolvedDto::DriveMissing {
                            letter: letter.to_string(),
                        }
                    }
                    UnresolvedReason::OneDriveMissing => RestoreUnresolvedDto::OneDriveMissing,
                    UnresolvedReason::UnknownPlace => RestoreUnresolvedDto::UnknownPlace,
                },
            },
            PlanStatus::Blocked { reason } => Self::Blocked {
                reason: match reason {
                    BlockReason::ProtectedLocation => RestoreBlockDto::ProtectedLocation,
                    BlockReason::ForeignHive => RestoreBlockDto::ForeignHive,
                    BlockReason::InvalidPath => RestoreBlockDto::InvalidPath,
                },
            },
        }
    }
}

impl From<&PlanActionsSummary> for RestoreActionsDto {
    fn from(actions: &PlanActionsSummary) -> Self {
        Self {
            create: actions.create.into(),
            overwrite: actions.overwrite.into(),
            rename: actions.rename.into(),
            skip: actions.skip.into(),
            identical: actions.identical.into(),
            failed: actions.failed.into(),
            links: actions.links,
        }
    }
}

impl From<UnsavedReason> for RestoreUnsavedReason {
    fn from(reason: UnsavedReason) -> Self {
        match reason {
            UnsavedReason::Failed => Self::Failed,
            UnsavedReason::ElevationDenied => Self::ElevationDenied,
            UnsavedReason::Unavailable => Self::Unavailable,
            UnsavedReason::Incomplete => Self::Incomplete,
        }
    }
}

impl From<PlanWarning> for RestoreWarningDto {
    fn from(warning: PlanWarning) -> Self {
        match warning {
            PlanWarning::IncompleteBackup { status } => Self::IncompleteBackup { status },
            PlanWarning::DifferentMachine { name } => Self::DifferentMachine { machine: name },
            PlanWarning::DifferentUser { old, new } => Self::DifferentUser { old, new },
            PlanWarning::OneDriveMissing => Self::OneDriveMissing,
            PlanWarning::OneDriveNew => Self::OneDriveNew,
            PlanWarning::SteamAccountChanged { from, to } => Self::SteamAccountChanged { from, to },
            PlanWarning::DifferentDriveLetter { letter, now } => Self::DifferentDriveLetter {
                drive: letter.to_string(),
                now: now.map(String::from),
            },
            PlanWarning::RunningApp { app, findings, .. } => Self::RunningApp { app, findings },
            PlanWarning::StartsPrograms { findings } => Self::StartsPrograms { findings },
            PlanWarning::InsufficientSpace { volume, missing } => Self::InsufficientSpace {
                drive: drive_name(&volume),
                missing,
            },
        }
    }
}

/// `D` for `D:\`, else the whole path.
fn drive_name(volume: &Path) -> String {
    let mut parts = volume.components();
    if let (Some(Component::Prefix(prefix)), Some(Component::RootDir), None) =
        (parts.next(), parts.next(), parts.next())
    {
        if let Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) = prefix.kind() {
            return char::from(letter).to_ascii_uppercase().to_string();
        }
    }
    shown(volume)
}
