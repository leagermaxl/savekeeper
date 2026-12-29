//! Programs, Wi-Fi and drivers of the backup, and running programs (SPEC-13 FR-13-10,
//! FR-13-14, §4.5). Nothing is started here: `sk_system::Winget` and
//! `sk_system::has_wifi_adapter` tell what can be restored.

use std::collections::{BTreeMap, BTreeSet};

use sk_backup::{ExportFile, ManifestExport, ManifestFinding};
use sk_core::env::Environment;
use sk_core::model::FindingId;
use sk_core::CancellationToken;
use sk_system::{
    installed_packages, program_list, saved_wifi_networks, wifi_profile_name, PackageId,
    WingetSource,
};

use super::checked::{self, ContentProblem};
use super::types::{
    ActionCount, DamagedList, EntryProblem, ManualProgram, PlannedDrivers, PlannedProgram,
    PlannedWifi, ProgramsPlan, RestorePlan,
};
use super::unsaved::{never_started, reason, unsaved};
use super::{PlanStatus, PlanWarning, UnsavedExport, UnsavedReason};
use crate::{OpenedBackup, RestoreError};

const WINGET_LIST: &str = "system/winget/winget.json";
const PROGRAMS_LIST: &str = "system/programs/programs.csv";
/// Largest list of programs that is read; real ones are some KiB.
const MAX_LIST: u64 = 16 << 20;
/// More packages than this are not a list of one computer.
const MAX_PACKAGES: usize = 10_000;
/// Largest Wi-Fi profile that is read; one with certificates of a company has some KiB.
pub(crate) const MAX_PROFILE: u64 = 1 << 20;

/// Adds what the exports of the `selected` findings have. Findings with damaged ones become
/// [`PlanStatus::Corrupted`], others that are not in the backup go to `plan.unsaved`; a backup
/// that is gone is an error.
pub(super) fn add_exports(
    plan: &mut RestorePlan,
    backup: &OpenedBackup,
    env: &Environment,
    selected: &BTreeSet<&FindingId>,
    cancel: &CancellationToken,
) -> Result<(), RestoreError> {
    let exports = backup.manifest.exports.iter();
    let exports = exports.filter(|export| selected.contains(&export.finding_id));
    plan.programs = programs(backup, env, exports.clone(), &mut plan.unsaved)?;
    for export in exports {
        match export.exporter_id.as_str() {
            "wifi" => {
                add_wifi(&mut plan.wifi, backup, env, export, cancel)?;
                let has_some = export.files.iter().any(is_profile);
                plan.unsaved.extend(missing(backup, export, has_some));
            }
            "drivers" if plan.drivers.is_none() => {
                plan.drivers = drivers(export);
                let has_some = plan.drivers.is_some();
                plan.unsaved.extend(missing(backup, export, has_some));
            }
            _ => {}
        }
    }
    plan.unsaved.extend(never_started(backup, selected));
    let lists = plan.programs.iter().flat_map(|programs| &programs.damaged);
    let profiles = plan.wifi.iter().filter(|wifi| wifi.network.is_none());
    let damaged: BTreeSet<&FindingId> = lists
        .map(|list| &list.finding)
        .chain(profiles.map(|wifi| &wifi.finding))
        .collect();
    for finding in &mut plan.findings {
        if finding.status == PlanStatus::Ready && damaged.contains(&finding.id) {
            finding.status = PlanStatus::Corrupted;
        }
    }
    Ok(())
}

/// The checked content of a file of an export.
pub(crate) fn read_export(
    backup: &OpenedBackup,
    file: &ExportFile,
    limit: u64,
) -> Result<Result<Vec<u8>, ContentProblem>, RestoreError> {
    let hash = Some(file.blake3.as_str());
    checked::read(backup, &file.archive_path, file.size, hash, limit)
}

/// `export` if the backup does not have all of it. `has_some`: it has something to restore.
fn missing(
    backup: &OpenedBackup,
    export: &ManifestExport,
    has_some: bool,
) -> Option<UnsavedExport> {
    let reason = reason(backup, export);
    let reason = reason.or((!has_some).then_some(UnsavedReason::Incomplete));
    reason.map(|reason| unsaved(export, reason))
}

/// `export` if it was made without the list `archive_path`. If it should have the list, that
/// one is damaged.
fn missing_list(
    backup: &OpenedBackup,
    export: &ManifestExport,
    archive_path: &str,
) -> Option<UnsavedExport> {
    let mut files = export.files.iter();
    if files.any(|file| file.archive_path == archive_path) {
        return None;
    }
    reason(backup, export).map(|reason| unsaved(export, reason))
}

/// `None` if the `selected` exports have nothing about programs. The list of programs that
/// winget does not know belongs to the list of packages, and need not be selected with it. Lists
/// that were not saved go to `not_saved`.
fn programs<'a>(
    backup: &OpenedBackup,
    env: &Environment,
    mut selected: impl Iterator<Item = &'a ManifestExport> + Clone,
    not_saved: &mut Vec<UnsavedExport>,
) -> Result<Option<ProgramsPlan>, RestoreError> {
    let is_selected = selected
        .clone()
        .any(|export| export.exporter_id == "programs");
    let winget = selected.find(|export| export.exporter_id == "winget");
    let mut planned = Vec::new();
    let mut lists = Vec::new();
    let mut manual = BTreeSet::new();
    let damaged =
        |export: &ManifestExport, archive_path: &str, problem, has_packages| DamagedList {
            finding: export.finding_id.clone(),
            archive_path: archive_path.to_owned(),
            problem,
            has_packages,
        };
    let without_packages = winget.and_then(|e| missing_list(backup, e, WINGET_LIST));
    let has_packages = without_packages.is_none();
    not_saved.extend(without_packages);
    if let Some(export) = winget.filter(|_| has_packages) {
        match packages(backup, export)? {
            Ok((packages, unknown)) => {
                let installed = installed_packages(packages.iter().map(PackageId::as_str), env);
                let packages = packages.into_iter().map(|package| {
                    let installed = installed.contains(package.as_str());
                    PlannedProgram {
                        package,
                        installed,
                        selected: !installed,
                    }
                });
                planned.extend(packages);
                manual.extend(unknown);
            }
            Err(problem) => lists.push(damaged(export, WINGET_LIST, problem, true)),
        }
    }
    let mut exports = backup.manifest.exports.iter();
    let list = exports.find(|export| export.exporter_id == "programs");
    let list = list.filter(|_| is_selected || winget.is_some());
    let without_list = list.and_then(|e| missing_list(backup, e, PROGRAMS_LIST));
    let has_list = without_list.is_none();
    not_saved.extend(without_list);
    if let Some(export) = list.filter(|_| has_list) {
        match without_package(backup, env, export, has_packages)? {
            Ok(programs) => manual.extend(programs),
            Err(problem) => lists.push(damaged(export, PROGRAMS_LIST, problem, false)),
        }
    }
    // Without packages there is something to say only if the other list is damaged.
    let finding = winget.map(|export| export.finding_id.clone());
    let finding = finding.or_else(|| lists.first().map(|list: &DamagedList| list.finding.clone()));
    Ok(finding.map(|finding| ProgramsPlan {
        finding,
        archive_path: WINGET_LIST.to_owned(),
        packages: planned,
        manual: manual.into_iter().collect(),
        damaged: lists,
    }))
}

/// The file `archive_path` of an export; the inner error says why it cannot be used.
fn read_list(
    backup: &OpenedBackup,
    export: &ManifestExport,
    archive_path: &str,
) -> Result<Result<Vec<u8>, EntryProblem>, RestoreError> {
    let mut files = export.files.iter();
    let Some(file) = files.find(|file| file.archive_path == archive_path) else {
        return Ok(Err(EntryProblem::MissingInArchive));
    };
    Ok(read_export(backup, file, MAX_LIST)?.map_err(|e| e.problem))
}

/// The packages of the list, and those that winget cannot install.
type Packages = (Vec<PackageId>, Vec<ManualProgram>);

fn packages(
    backup: &OpenedBackup,
    export: &ManifestExport,
) -> Result<Result<Packages, EntryProblem>, RestoreError> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct List {
        sources: Vec<Source>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Source {
        #[serde(default)]
        packages: Vec<Package>,
        source_details: Option<Details>,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Package {
        package_identifier: String,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Details {
        name: Option<String>,
    }

    let bytes = match read_list(backup, export, WINGET_LIST)? {
        Ok(bytes) => bytes,
        Err(problem) => return Ok(Err(problem)),
    };
    let Ok(list) = serde_json::from_slice::<List>(&bytes) else {
        return Ok(Err(EntryProblem::Corrupted));
    };
    let count: usize = list.sources.iter().map(|s| s.packages.len()).sum();
    if count > MAX_PACKAGES {
        return Ok(Err(EntryProblem::Corrupted));
    }
    let mut packages = Vec::new();
    let mut manual = Vec::new();
    let mut seen = BTreeSet::new();
    for source in list.sources {
        let name = source.source_details.and_then(|details| details.name);
        let source_name = name.as_deref().and_then(WingetSource::from_name);
        for package in source.packages {
            let id = package.package_identifier;
            // winget ignores the case.
            if !seen.insert(id.to_lowercase()) {
                continue;
            }
            match source_name.and_then(|source| PackageId::new(&id, source)) {
                Some(package) => packages.push(package),
                None => manual.push(ManualProgram {
                    name: id,
                    publisher: None,
                    version: None,
                }),
            }
        }
    }
    Ok(Ok((packages, manual)))
}

/// The programs of `programs.csv` that are not here and that winget did not know. Without the
/// list of packages (`has_packages`) these are also the ones that nobody asked winget about.
fn without_package(
    backup: &OpenedBackup,
    env: &Environment,
    export: &ManifestExport,
    has_packages: bool,
) -> Result<Result<Vec<ManualProgram>, EntryProblem>, RestoreError> {
    let bytes = match read_list(backup, export, PROGRAMS_LIST)? {
        Ok(bytes) => bytes,
        Err(problem) => return Ok(Err(problem)),
    };
    let Some(programs) = program_list(&String::from_utf8_lossy(&bytes)) else {
        return Ok(Err(EntryProblem::Corrupted));
    };
    let here = env.installed_programs.iter();
    let here: BTreeSet<String> = here.map(|program| program.name.to_lowercase()).collect();
    let programs = programs
        .into_iter()
        .filter(|p| p.in_winget == Some(false) || (!has_packages && p.in_winget.is_none()))
        .filter(|p| !here.contains(&p.name.to_lowercase()))
        .map(|program| ManualProgram {
            name: program.name,
            publisher: program.publisher,
            version: program.version,
        });
    Ok(Ok(programs.collect()))
}

/// Adds the profiles of `export`. A network that has a profile for each of two adapters is there
/// once.
fn add_wifi(
    wifi: &mut Vec<PlannedWifi>,
    backup: &OpenedBackup,
    env: &Environment,
    export: &ManifestExport,
    cancel: &CancellationToken,
) -> Result<(), RestoreError> {
    // If they cannot be read, the restore finds out.
    let here = saved_wifi_networks(env).unwrap_or_default();
    for file in &export.files {
        let Some(name) = strip_suffix_ci(name(file), ".xml") else {
            continue;
        };
        if cancel.is_cancelled() {
            return Err(RestoreError::Cancelled);
        }
        let network = match read_export(backup, file, MAX_PROFILE)? {
            Ok(xml) => wifi_profile_name(&xml),
            Err(_) => None,
        };
        if network.is_some() && wifi.iter().any(|other| other.network == network) {
            continue;
        }
        wifi.push(PlannedWifi {
            finding: export.finding_id.clone(),
            archive_path: file.archive_path.clone(),
            name: name.to_owned(),
            exists: network.as_ref().is_some_and(|name| here.contains(name)),
            network,
            selected: true,
        });
    }
    Ok(())
}

fn is_profile(file: &ExportFile) -> bool {
    strip_suffix_ci(name(file), ".xml").is_some()
}

fn drivers(export: &ManifestExport) -> Option<PlannedDrivers> {
    let mut files = ActionCount::default();
    let mut packages = 0;
    for file in &export.files {
        files.add(file.size);
        packages += u64::from(strip_suffix_ci(name(file), ".inf").is_some());
    }
    (packages > 0).then(|| PlannedDrivers {
        finding: export.finding_id.clone(),
        packages,
        files,
    })
}

/// Name of the file before the backup escaped it.
pub(crate) fn name(file: &ExportFile) -> &str {
    let path = file.original_name.as_ref().unwrap_or(&file.archive_path);
    path.rsplit('/').next().unwrap_or(path)
}

pub(crate) fn strip_suffix_ci<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
    let (start, end) = name.split_at_checked(name.len().checked_sub(suffix.len())?)?;
    end.eq_ignore_ascii_case(suffix).then_some(start)
}

/// Running programs among the `findings` that have something to restore.
pub(super) fn running_apps<'a>(
    env: &Environment,
    findings: impl Iterator<Item = &'a ManifestFinding>,
) -> Vec<PlanWarning> {
    let running: BTreeSet<String> = env
        .running_processes
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let mut apps: BTreeMap<&str, (BTreeSet<String>, Vec<FindingId>)> = BTreeMap::new();
    for finding in findings {
        let Some(app) = &finding.app else { continue };
        let names = app.process_names.iter().map(|name| name.to_lowercase());
        let names: Vec<String> = names.filter(|name| running.contains(name)).collect();
        if !names.is_empty() {
            let (processes, findings) = apps.entry(&app.name).or_default();
            processes.extend(names);
            findings.push(finding.id.clone());
        }
    }
    apps.into_iter()
        .map(|(app, (processes, findings))| PlanWarning::RunningApp {
            app: app.to_owned(),
            processes: processes.into_iter().collect(),
            findings,
        })
        .collect()
}
