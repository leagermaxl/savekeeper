//! The backup in words, and what of it is not restored.

use std::collections::BTreeSet;
use std::path::Path;

use sk_backup::BackupManifest;
use sk_core::model::FindingId;
use sk_restore::ApplySteps;

use super::content::{has, has_content, kept, step_name, way, Kept, Way};
use super::plan_text::push_some;
use crate::cli::StepArg;

const STEPS: [StepArg; 5] = [
    StepArg::Programs,
    StepArg::Files,
    StepArg::Registry,
    StepArg::Wifi,
    StepArg::Drivers,
];

/// `damaged`: findings of no step whose files are damaged, as far as they were read.
pub(super) fn head(
    path: &Path,
    manifest: &BackupManifest,
    steps: ApplySteps,
    damaged: &BTreeSet<FindingId>,
) -> Vec<String> {
    let made = manifest.created_at;
    let mut lines = vec![
        format!("Backup: {}", path.display()),
        format!(
            "  made {} {:02}:{:02} UTC by SaveKeeper {}",
            made.date(),
            made.hour(),
            made.minute(),
            manifest.app_version
        ),
    ];
    let names = |steps: Vec<StepArg>| {
        let names: Vec<&str> = steps.into_iter().map(step_name).collect();
        names.join(", ")
    };
    let (requested, others): (Vec<_>, Vec<_>) =
        STEPS.into_iter().partition(|step| has(steps, *step));
    // For a step: whether there is a finding, and one with something in the backup.
    let is_there = |step: StepArg, with_content: bool| {
        let mut findings = manifest.findings.iter();
        findings.any(|f| way(f) == Way::Step(step) && (!with_content || has_content(manifest, f)))
    };
    lines.push(format!("Steps: {}", names(requested.clone())));
    let (saved, empty): (Vec<_>, Vec<_>) = (others.into_iter())
        .filter(|step| is_there(*step, false))
        .partition(|step| is_there(*step, true));
    if !saved.is_empty() {
        lines.push(format!(
            "Not restored, because --steps does not name it: {}",
            names(saved)
        ));
    }
    let mut nothing = empty;
    nothing.extend(requested.into_iter().filter(|step| !is_there(*step, true)));
    if !nothing.is_empty() {
        lines.push(format!("The backup has nothing for: {}", names(nothing)));
    }
    by_hand(&mut lines, manifest, damaged);
    lines
}

/// The exports that no step restores. Only what the backup has is said to be there: the user may
/// delete the original.
fn by_hand(lines: &mut Vec<String>, manifest: &BackupManifest, damaged: &BTreeSet<FindingId>) {
    let (mut whole, mut part, mut none) = (Vec::new(), Vec::new(), Vec::new());
    for finding in &manifest.findings {
        let Way::ByHand(exporter) = way(finding) else {
            continue;
        };
        let title = &finding.title;
        match kept(manifest, finding) {
            Kept::Nothing(reason) => none.push(format!("{title} ({exporter}): {reason}")),
            Kept::Part(reason) => part.push(format!("{title} (system/{exporter}): {reason}")),
            Kept::Whole if damaged.contains(&finding.id) => part.push(format!(
                "{title} (system/{exporter}): files are damaged or missing"
            )),
            Kept::Whole => whole.push(format!("{title} (system/{exporter})")),
        }
    }
    for (heading, mut names) in [
        (
            "SaveKeeper does not restore these, their files in the backup are for you:",
            whole,
        ),
        (
            "warning: NOT ALL of these is in the backup, and SaveKeeper does not restore them:",
            part,
        ),
        ("warning: these are NOT in the backup:", none),
    ] {
        if !names.is_empty() {
            lines.push(heading.to_owned());
            push_some(lines, &mut names);
        }
    }
}
