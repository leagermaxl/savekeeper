//! Exports that the backup does not have, or only in part (SPEC-13 §4.2). The backup is not
//! damaged then: it was made without them, and its manifest says so.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use sk_backup::{ExportStatus, FindingStatus, ManifestExport, ManifestTarget};
use sk_core::model::FindingId;

use crate::OpenedBackup;

/// Exporters whose files a restore uses.
const USED: [&str; 4] = ["winget", "programs", "wifi", "drivers"];

/// An export that was not saved, or only in part. What the backup has of it is restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsavedExport {
    /// Its finding; the status is not [`PlanStatus::Corrupted`](crate::PlanStatus::Corrupted)
    /// because of this.
    pub finding: FindingId,
    /// `winget`, `programs`, `wifi` or `drivers`.
    pub exporter_id: String,
    /// Why.
    pub reason: UnsavedReason,
}

/// Why an export is not in the backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnsavedReason {
    /// The export has failed.
    Failed,
    /// The user did not allow the administrator rights for it.
    ElevationDenied,
    /// The other computer had nothing to export, or could not do it. Not an error of the
    /// restore.
    Unavailable,
    /// Only a part is saved, or the backup was stopped before.
    Incomplete,
}

impl UnsavedReason {
    /// Text for the report.
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Failed => "not in the backup: the export failed",
            Self::ElevationDenied => "not in the backup: administrator rights were not allowed",
            Self::Unavailable => {
                "not in the backup: there was nothing to export, or the other computer could not \
                 do it"
            }
            Self::Incomplete => "not all of it is in the backup",
        }
    }
}

/// Why `export` is not complete; `None` if the backup has to have all of its files.
pub(super) fn reason(backup: &OpenedBackup, export: &ManifestExport) -> Option<UnsavedReason> {
    match export.status {
        ExportStatus::Failed => Some(UnsavedReason::Failed),
        ExportStatus::ElevationDenied => Some(UnsavedReason::ElevationDenied),
        ExportStatus::Unavailable => Some(UnsavedReason::Unavailable),
        ExportStatus::Complete => {
            // One saved file is enough for the status of the export.
            let mut findings = backup.manifest.findings.iter();
            let finding = findings.find(|finding| finding.id == export.finding_id);
            finding
                .is_some_and(|finding| finding.status != FindingStatus::Complete)
                .then_some(UnsavedReason::Incomplete)
        }
    }
}

pub(super) fn unsaved(export: &ManifestExport, reason: UnsavedReason) -> UnsavedExport {
    UnsavedExport {
        finding: export.finding_id.clone(),
        exporter_id: export.exporter_id.clone(),
        reason,
    }
}

/// Findings whose exports a stopped backup did not come to. The list of programs belongs to the
/// list of packages.
pub(super) fn never_started(
    backup: &OpenedBackup,
    selected: &BTreeSet<&FindingId>,
) -> Vec<UnsavedExport> {
    let manifest = &backup.manifest;
    let findings = manifest.findings.iter();
    let exports: Vec<(&FindingId, &str)> = findings
        .filter_map(|finding| match &finding.target {
            ManifestTarget::SystemExport { exporter_id, .. } => {
                Some((&finding.id, exporter_id.as_str()))
            }
            _ => None,
        })
        .filter(|(_, exporter)| USED.contains(exporter))
        .collect();
    let mut selected_exports = exports.iter().filter(|(id, _)| selected.contains(id));
    let has_packages = selected_exports.any(|(_, exporter)| *exporter == "winget");
    let started: BTreeSet<&FindingId> = manifest.exports.iter().map(|e| &e.finding_id).collect();
    exports
        .into_iter()
        .filter(|(id, exporter)| {
            !started.contains(id)
                && (selected.contains(id) || (has_packages && *exporter == "programs"))
        })
        .map(|(finding, exporter)| UnsavedExport {
            finding: finding.clone(),
            exporter_id: exporter.to_owned(),
            reason: UnsavedReason::Incomplete,
        })
        .collect()
}
