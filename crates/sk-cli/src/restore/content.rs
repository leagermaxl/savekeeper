//! What a backup has for the steps of a restore.

use std::collections::BTreeSet;

use sk_backup::{
    BackupManifest, BackupStatus, ExportStatus, FindingStatus, ManifestFinding, ManifestTarget,
};
use sk_core::model::FindingId;
use sk_restore::ApplySteps;

use crate::cli::StepArg;

/// What brings a finding back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way<'a> {
    Step(StepArg),
    /// No step does: the files of this exporter are for the user.
    ByHand(&'a str),
}

pub(super) fn way(finding: &ManifestFinding) -> Way<'_> {
    match &finding.target {
        ManifestTarget::FileSet { .. } | ManifestTarget::File { .. } => Way::Step(StepArg::Files),
        ManifestTarget::Registry { .. } => Way::Step(StepArg::Registry),
        ManifestTarget::SystemExport { exporter_id, .. } => match exporter_id.as_str() {
            "winget" | "programs" => Way::Step(StepArg::Programs),
            "wifi" => Way::Step(StepArg::Wifi),
            "drivers" => Way::Step(StepArg::Drivers),
            other => Way::ByHand(other),
        },
    }
}

pub(super) fn has(steps: ApplySteps, step: StepArg) -> bool {
    match step {
        StepArg::Programs => steps.programs,
        StepArg::Files => steps.files,
        StepArg::Registry => steps.registry,
        StepArg::Wifi => steps.wifi,
        StepArg::Drivers => steps.drivers,
    }
}

pub(super) fn steps_of(args: &[StepArg]) -> ApplySteps {
    ApplySteps {
        programs: args.contains(&StepArg::Programs),
        files: args.contains(&StepArg::Files),
        registry: args.contains(&StepArg::Registry),
        wifi: args.contains(&StepArg::Wifi),
        drivers: args.contains(&StepArg::Drivers),
    }
}

pub(super) fn step_name(step: StepArg) -> &'static str {
    match step {
        StepArg::Programs => "programs",
        StepArg::Files => "files",
        StepArg::Registry => "registry",
        StepArg::Wifi => "wifi",
        StepArg::Drivers => "drivers",
    }
}

/// What the backup has of an export, and why not all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kept {
    Whole,
    Part(&'static str),
    Nothing(&'static str),
}

/// What the manifest says about the files of the export `finding`.
pub(super) fn kept(manifest: &BackupManifest, finding: &ManifestFinding) -> Kept {
    let mut exports = manifest.exports.iter();
    let Some(export) = exports.find(|export| export.finding_id == finding.id) else {
        return Kept::Nothing("the backup ended before it was saved");
    };
    let reason = match export.status {
        ExportStatus::Complete => None,
        ExportStatus::Failed => Some("the export failed"),
        ExportStatus::ElevationDenied => {
            Some("administrator rights were not allowed when the backup was made")
        }
        ExportStatus::Unavailable => {
            Some("there was nothing to export, or the other computer could not do it")
        }
    };
    if export.files.is_empty() {
        return Kept::Nothing(reason.unwrap_or("the export has no files"));
    }
    match (reason, finding.status) {
        (Some(reason), _) => Kept::Part(reason),
        (None, FindingStatus::Complete) => Kept::Whole,
        (None, _) => Kept::Part("some of its files could not be saved"),
    }
}

/// Whether the backup has something of `finding`, by its manifest.
pub(super) fn has_content(manifest: &BackupManifest, finding: &ManifestFinding) -> bool {
    match finding.target {
        ManifestTarget::FileSet { .. } | ManifestTarget::File { .. } => {
            has_entries(manifest, &finding.id)
        }
        ManifestTarget::Registry { .. } => finding.archive_path.is_some(),
        ManifestTarget::SystemExport { .. } => !matches!(kept(manifest, finding), Kept::Nothing(_)),
    }
}

/// The findings that no step restores.
pub(super) fn by_hand(manifest: &BackupManifest) -> BTreeSet<FindingId> {
    let findings = manifest.findings.iter();
    let findings = findings.filter(|finding| matches!(way(finding), Way::ByHand(_)));
    findings.map(|finding| finding.id.clone()).collect()
}

/// The findings that `steps` restore.
pub(super) fn selection(manifest: &BackupManifest, steps: ApplySteps) -> BTreeSet<FindingId> {
    let findings = manifest.findings.iter();
    findings
        .filter(|finding| matches!(way(finding), Way::Step(step) if has(steps, step)))
        .map(|finding| finding.id.clone())
        .collect()
}

/// Files and registry keys of `steps` that the backup has only in part, or not at all. The plan
/// tells it of the exports.
pub(super) fn not_saved(
    manifest: &BackupManifest,
    steps: ApplySteps,
) -> impl Iterator<Item = &ManifestFinding> {
    let findings = manifest.findings.iter();
    findings.filter(move |finding| {
        let is_failed = matches!(
            finding.status,
            FindingStatus::Partial | FindingStatus::Failed
        );
        let step = match way(finding) {
            Way::Step(step @ (StepArg::Files | StepArg::Registry)) => step,
            _ => return false,
        };
        is_failed && has(steps, step)
    })
}

/// Whether the finding has files or folders in the backup. One without them was empty.
pub(super) fn has_entries(manifest: &BackupManifest, id: &FindingId) -> bool {
    manifest.entries.iter().any(|entry| entry.finding_id == *id)
}

/// Whether the backup has all that `steps` should restore, as far as its manifest tells.
pub(super) fn is_whole(manifest: &BackupManifest, steps: ApplySteps) -> bool {
    let is_finished = match manifest.status {
        BackupStatus::Complete | BackupStatus::CompleteWithIssues => true,
        BackupStatus::Incomplete | BackupStatus::VerifyFailed => false,
    };
    is_finished && not_saved(manifest, steps).next().is_none()
}
