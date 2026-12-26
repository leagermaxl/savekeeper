//! Programs, Wi-Fi and drivers of the backup, and running programs (SPEC-13 FR-13-10,
//! FR-13-14, §4.5). Nothing is started here: T-13-07 finds out what can be installed.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use sk_backup::{ExportFile, ManifestExport, ManifestFinding};
use sk_core::env::Environment;
use sk_core::model::FindingId;

use super::types::{
    ActionCount, PlannedDrivers, PlannedProgram, PlannedWifi, ProgramsPlan, RestorePlan,
};
use super::PlanWarning;
use crate::OpenedBackup;

const WINGET_LIST: &str = "system/winget/winget.json";
/// Largest list of programs that is read; real ones are some KiB.
const MAX_LIST: u64 = 16 << 20;

/// Adds what the exports of the `selected` findings have.
pub(super) fn add_exports(
    plan: &mut RestorePlan,
    backup: &OpenedBackup,
    selected: &BTreeSet<&FindingId>,
) {
    let exports = backup.manifest.exports.iter();
    for export in exports.filter(|export| selected.contains(&export.finding_id)) {
        match export.exporter_id.as_str() {
            "winget" if plan.programs.is_none() => plan.programs = programs(backup, export),
            "wifi" => plan.wifi.extend(wifi(export)),
            "drivers" if plan.drivers.is_none() => plan.drivers = drivers(export),
            _ => {}
        }
    }
}

/// `None` if the list is missing or damaged.
fn programs(backup: &OpenedBackup, export: &ManifestExport) -> Option<ProgramsPlan> {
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

    let file = export
        .files
        .iter()
        .find(|f| f.archive_path == WINGET_LIST)?;
    let read = |content: &mut dyn Read| {
        let mut bytes = Vec::new();
        content
            .take(MAX_LIST)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    };
    let bytes = backup.read_file(&file.archive_path, read).ok()?.ok()?;
    let list: List = serde_json::from_slice(&bytes).ok()?;
    let mut packages = Vec::new();
    let mut seen = BTreeSet::new();
    for source in list.sources {
        let name = source.source_details.and_then(|details| details.name);
        for package in source.packages {
            let program = PlannedProgram {
                id: package.package_identifier,
                source: name.clone(),
            };
            if seen.insert(program.clone()) {
                packages.push(program);
            }
        }
    }
    Some(ProgramsPlan {
        finding: export.finding_id.clone(),
        archive_path: file.archive_path.clone(),
        packages,
    })
}

fn wifi(export: &ManifestExport) -> impl Iterator<Item = PlannedWifi> + '_ {
    export.files.iter().filter_map(|file| {
        let name = strip_suffix_ci(name(file), ".xml")?;
        Some(PlannedWifi {
            finding: export.finding_id.clone(),
            archive_path: file.archive_path.clone(),
            name: name.to_owned(),
        })
    })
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
fn name(file: &ExportFile) -> &str {
    let path = file.original_name.as_ref().unwrap_or(&file.archive_path);
    path.rsplit('/').next().unwrap_or(path)
}

fn strip_suffix_ci<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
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
