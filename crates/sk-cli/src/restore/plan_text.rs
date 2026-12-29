//! What `restore` says before it changes anything.

use std::path::Path;

use indicatif::HumanBytes;
use sk_backup::{BackupStatus, FindingStatus};
use sk_core::model::FindingId;
use sk_engine::PreparedRestore;
use sk_restore::{
    ApplySteps, BlockReason, Conflict, ConflictKind, ConflictStrategy, EntryProblem, FileAction,
    ManualProgram, PlanActionsSummary, PlanStatus, PlanWarning, PlannedFinding, RestorePlan,
    UnresolvedReason, UnsavedReason,
};

use super::content::{has_entries, not_saved, way, Way};
use crate::cli::StepArg;

/// Items of a list that are printed.
pub(super) const SHOWN: usize = 20;

/// What happens to the things of `steps`.
pub(super) fn plan(prepared: &PreparedRestore, steps: ApplySteps) -> Vec<String> {
    let (plan, backup) = (&prepared.plan, prepared.backup());
    let mut lines = Vec::new();
    for warning in &plan.warnings {
        lines.push(format!("warning: {}", warning_text(warning, plan)));
    }
    for finding in not_saved(&backup.manifest, steps) {
        let text = match finding.status {
            FindingStatus::Failed => "could not be saved when the backup was made",
            _ => "is not saved completely in the backup",
        };
        lines.push(format!("warning: \"{}\" {text}", finding.title));
    }
    if steps.programs {
        push_part(&mut lines, programs(plan));
    }
    if steps.files {
        lines.push("Files:".to_owned());
        let findings = plan.findings.iter();
        for finding in findings.filter(|f| is_of(backup, f, StepArg::Files)) {
            lines.extend(files(prepared, finding));
        }
        let totals = &plan.totals.actions;
        lines.push(format!("  in all: {}", actions(totals)));
    }
    if steps.registry {
        let mut part = vec!["Registry:".to_owned()];
        let findings = plan.findings.iter();
        let findings = findings.filter(|f| is_of(backup, f, StepArg::Registry));
        part.extend(findings.map(registry));
        push_part(&mut lines, part);
    }
    if steps.wifi {
        push_part(&mut lines, wifi(plan));
    }
    if steps.drivers {
        let mut part = vec!["Drivers:".to_owned()];
        if let Some(drivers) = &plan.drivers {
            // Of an elevated process Windows does not ask.
            let rights = match prepared.env().is_elevated {
                true => "SaveKeeper has the administrator rights for them",
                false => "Windows will ask for administrator rights",
            };
            part.push(format!(
                "  {} packages, {}: {rights}",
                drivers.packages,
                HumanBytes(drivers.files.bytes)
            ));
        }
        part.extend(unsaved(plan, &["drivers"]));
        push_part(&mut lines, part);
    }
    lines
}

/// Adds a heading with its lines, if it has some.
fn push_part(lines: &mut Vec<String>, part: Vec<String>) {
    if part.len() > 1 {
        lines.extend(part);
    }
}

/// Whether the steps would bring back all of the plan. What the other computer did not have is
/// not a problem.
pub(super) fn is_whole(prepared: &PreparedRestore) -> bool {
    let plan = &prepared.plan;
    let manifest = &prepared.backup().manifest;
    let is_problem = |warning: &PlanWarning| {
        matches!(
            warning,
            PlanWarning::InsufficientSpace { .. } | PlanWarning::RunningApp { .. }
        )
    };
    // The user wanted another file there, but something in its place cannot be replaced.
    let is_left = |f: &PlannedFinding| {
        let is_wanted = matches!(
            f.strategy,
            ConflictStrategy::Overwrite | ConflictStrategy::Rename
        );
        is_wanted && f.actions.skip.files > 0
    };
    // An empty folder has nothing to restore, with or without a place for it.
    let mut findings = plan
        .findings
        .iter()
        .filter(|f| !is_of(prepared.backup(), f, StepArg::Files) || has_entries(manifest, &f.id));
    let mut unsaved = plan.unsaved.iter();
    findings.all(|f| f.status == PlanStatus::Ready && f.actions.failed.files == 0 && !is_left(f))
        && unsaved.all(|export| export.reason == UnsavedReason::Unavailable)
        && !plan.warnings.iter().any(is_problem)
}

fn is_of(backup: &sk_restore::OpenedBackup, finding: &PlannedFinding, step: StepArg) -> bool {
    let mut findings = backup.manifest.findings.iter();
    let saved = findings.find(|saved| saved.id == finding.id);
    saved.is_some_and(|saved| way(saved) == Way::Step(step))
}

fn files(prepared: &PreparedRestore, finding: &PlannedFinding) -> Vec<String> {
    let title = &finding.title;
    let place = || {
        format!(
            "what was saved of it is in files/{} of the backup",
            finding.id.as_str()
        )
    };
    let mut lines = Vec::new();
    if !has_entries(&prepared.backup().manifest, &finding.id) {
        return vec![format!("  \"{title}\": nothing was saved")];
    }
    match &finding.status {
        PlanStatus::Ready | PlanStatus::Corrupted => {
            let root = finding.target_root.as_deref().unwrap_or(Path::new(""));
            lines.push(format!("  \"{title}\" -> {}", root.display()));
            lines.push(format!("    {}", actions(&finding.actions)));
        }
        PlanStatus::Unresolved { reason } => lines.push(format!(
            "  \"{title}\" CANNOT be restored: {}; {}",
            unresolved(reason),
            place()
        )),
        PlanStatus::Blocked { reason } => lines.push(format!(
            "  \"{title}\" CANNOT be restored: {}; {}",
            blocked(*reason),
            place()
        )),
    }
    let conflicts = prepared
        .plan
        .plan_conflicts(prepared.backup(), &finding.id)
        .filter(|conflict| conflict.kind != ConflictKind::Identical);
    let mut count = 0;
    for conflict in conflicts {
        count += 1;
        if count <= SHOWN {
            lines.push(format!("    exists: {}", conflict_text(&conflict)));
        }
    }
    more(&mut lines, count);
    for failed in finding.failed.iter().take(SHOWN) {
        let problem = problem(failed.problem);
        lines.push(format!("    not restored: {}: {problem}", failed.entry));
    }
    let failed = usize::try_from(finding.actions.failed.files).unwrap_or(usize::MAX);
    more(&mut lines, failed.max(finding.failed.len()));
    lines
}

fn more(lines: &mut Vec<String>, count: usize) {
    if count > SHOWN {
        lines.push(format!("    and {} more", count - SHOWN));
    }
}

fn actions(actions: &PlanActionsSummary) -> String {
    let written = actions.written();
    let mut parts = vec![format!(
        "{} to write, {}",
        written.files,
        HumanBytes(written.bytes)
    )];
    for (count, text) in [
        (actions.create.files, "new"),
        (
            actions.overwrite.files,
            "replace a file, the old one is kept",
        ),
        (actions.rename.files, "under another name"),
        (
            actions.skip.files,
            "NOT written: something different is there and stays",
        ),
        (actions.identical.files, "the same already"),
        (actions.failed.files, "CANNOT be restored"),
        (
            actions.links,
            "links, which are not made again (the report lists them)",
        ),
    ] {
        if count > 0 {
            parts.push(format!("{count} {text}"));
        }
    }
    parts.join("; ")
}

fn conflict_text(conflict: &Conflict) -> String {
    let kind = match conflict.kind {
        ConflictKind::TargetNewer => "newer here, or as old",
        ConflictKind::TargetOlder => "older here",
        ConflictKind::TypeMismatch => "a folder or link here, a file in the backup, or the reverse",
        ConflictKind::Identical => "the same",
    };
    let action = match &conflict.resolution {
        FileAction::Create => "is written".to_owned(),
        FileAction::Overwrite => "is replaced".to_owned(),
        FileAction::Rename(path) => format!("the saved one becomes {}", path.display()),
        FileAction::Skip | FileAction::SkipIdentical => "stays".to_owned(),
    };
    format!("{} ({kind}): {action}", conflict.target.display())
}

fn registry(finding: &PlannedFinding) -> String {
    let title = &finding.title;
    match (&finding.status, &finding.registry) {
        (PlanStatus::Ready, Some(key)) if key.exists => format!(
            "  \"{title}\" -> {}: its values replace the present ones, others stay",
            key.key
        ),
        (PlanStatus::Ready, Some(key)) => format!("  \"{title}\" -> {}: a new key", key.key),
        (PlanStatus::Ready, None) => format!("  \"{title}\": not in the backup"),
        (PlanStatus::Corrupted, _) => {
            format!("  \"{title}\" CANNOT be restored: it is damaged in the backup")
        }
        (PlanStatus::Unresolved { reason }, _) => {
            format!("  \"{title}\" CANNOT be restored: {}", unresolved(reason))
        }
        (PlanStatus::Blocked { reason }, _) => {
            format!("  \"{title}\" CANNOT be restored: {}", blocked(*reason))
        }
    }
}

fn programs(plan: &RestorePlan) -> Vec<String> {
    let mut lines = vec!["Programs:".to_owned()];
    if let Some(programs) = &plan.programs {
        for list in &programs.damaged {
            lines.push(format!(
                "  the list {} cannot be used: {}",
                list.archive_path,
                problem(list.problem)
            ));
        }
        let ids = |selected: bool| -> Vec<String> {
            let packages = programs.packages.iter();
            let packages = packages.filter(|program| program.selected == selected);
            packages.map(|p| p.package.as_str().to_owned()).collect()
        };
        let (mut install, mut here) = (ids(true), ids(false));
        if !install.is_empty() {
            lines.push("  winget installs, in the newest version:".to_owned());
            // The user agrees to all of them.
            lines.append(&mut install.iter_mut().map(|id| format!("    {id}")).collect());
        }
        if !here.is_empty() {
            lines.push("  installed already:".to_owned());
            push_some(&mut lines, &mut here);
        }
        lines.extend(manual(&programs.manual));
    }
    lines.extend(unsaved(plan, &["winget", "programs"]));
    lines
}

/// Programs that the user has to install.
pub(super) fn manual(programs: &[ManualProgram]) -> Vec<String> {
    let mut lines = Vec::new();
    if !programs.is_empty() {
        lines.push("  winget does not have these, install them yourself:".to_owned());
        let name = |program: &ManualProgram| match &program.version {
            Some(version) => format!("{} {version}", program.name),
            None => program.name.clone(),
        };
        push_some(&mut lines, &mut programs.iter().map(name).collect());
    }
    lines
}

fn wifi(plan: &RestorePlan) -> Vec<String> {
    let mut lines = vec!["Wi-Fi:".to_owned()];
    for wifi in &plan.wifi {
        let text = match (&wifi.network, wifi.exists) {
            (None, _) => format!("\"{}\" CANNOT be restored: it is damaged", wifi.name),
            (Some(name), true) => format!("\"{name}\": is here already and stays as it is"),
            (Some(name), false) => format!("\"{name}\": is added"),
        };
        lines.push(format!("  {text}"));
    }
    lines.extend(unsaved(plan, &["wifi"]));
    lines
}

fn unsaved(plan: &RestorePlan, exporters: &[&str]) -> Vec<String> {
    let exports = plan.unsaved.iter();
    let exports = exports.filter(|export| exporters.contains(&export.exporter_id.as_str()));
    let text = |reason| format!("  {}", unsaved_text(reason));
    exports.map(|export| text(export.reason)).collect()
}

pub(super) fn unsaved_text(reason: UnsavedReason) -> &'static str {
    match reason {
        UnsavedReason::Failed => "not in the backup: the export failed",
        UnsavedReason::ElevationDenied => {
            "not in the backup: administrator rights were not allowed when it was made"
        }
        UnsavedReason::Unavailable => {
            "not in the backup: there was nothing to export, or the other computer could not do it"
        }
        UnsavedReason::Incomplete => "not all of it is in the backup",
    }
}

fn unresolved(reason: &UnresolvedReason) -> String {
    match reason {
        UnresolvedReason::ProgramMissing { app } => {
            format!("\"{app}\" is not installed here; install it and try again")
        }
        UnresolvedReason::DriveMissing { letter } => format!("there is no drive {letter}:"),
        UnresolvedReason::OneDriveMissing => {
            "OneDrive is not set up here; sign in and try again".to_owned()
        }
        UnresolvedReason::UnknownPlace => "this computer has no such place".to_owned(),
    }
}

fn blocked(reason: BlockReason) -> &'static str {
    match reason {
        BlockReason::ProtectedLocation => "SaveKeeper does not write to this place",
        BlockReason::ForeignHive => "only keys of HKEY_CURRENT_USER are restored",
        BlockReason::InvalidPath => "the path cannot be used here",
    }
}

fn problem(problem: EntryProblem) -> &'static str {
    match problem {
        EntryProblem::Corrupted => "it is damaged in the backup",
        EntryProblem::MissingInArchive => "it is missing in the backup",
        EntryProblem::Blocked(reason) => blocked(reason),
    }
}

fn warning_text(warning: &PlanWarning, plan: &RestorePlan) -> String {
    match warning {
        PlanWarning::IncompleteBackup { status } => match status {
            BackupStatus::VerifyFailed => {
                "the check after the backup found damaged files; they are not restored".to_owned()
            }
            BackupStatus::Incomplete => {
                "the backup was not finished, a part of the files is missing".to_owned()
            }
            BackupStatus::Complete | BackupStatus::CompleteWithIssues => {
                "some files could not be saved when the backup was made".to_owned()
            }
        },
        PlanWarning::DifferentMachine { name } => {
            format!("the backup is from the computer \"{name}\"")
        }
        PlanWarning::DifferentUser { old, new } => {
            format!("the profile folder was \"{old}\"; the files go to \"{new}\"")
        }
        PlanWarning::OneDriveMissing => {
            "folders were in OneDrive, and it is not set up here".to_owned()
        }
        PlanWarning::OneDriveNew => {
            "folders are in OneDrive here: the restored files get uploaded".to_owned()
        }
        PlanWarning::SteamAccountChanged { from, to } => {
            format!("the Steam account {from} was not used here; its files go to {to}")
        }
        PlanWarning::DifferentDriveLetter { letter, now } => match now {
            Some(now) => format!("the drive {letter}: of the backup is {now}: here"),
            None => format!("the drive {letter}: is missing or is another disk"),
        },
        PlanWarning::RunningApp { app, processes, .. } => format!(
            "\"{app}\" is running ({}): close it, or its files are not restored",
            processes.join(", ")
        ),
        PlanWarning::StartsPrograms { findings } => format!(
            "Windows may run commands of these registry keys, restore them only from a backup \
             that you trust: {}",
            titles(findings, plan)
        ),
        PlanWarning::InsufficientSpace { volume, missing } => format!(
            "{} needs {} more free space: its files are not restored",
            volume.display(),
            HumanBytes(*missing)
        ),
    }
}

fn titles(ids: &[FindingId], plan: &RestorePlan) -> String {
    let title = |id: &FindingId| plan.findings.iter().find(|finding| finding.id == *id);
    let titles = ids.iter().filter_map(title);
    let titles: Vec<String> = titles.map(|f| format!("\"{}\"", f.title)).collect();
    titles.join(", ")
}

/// Adds the first `names`, one on each line.
pub(super) fn push_some(lines: &mut Vec<String>, names: &mut Vec<String>) {
    let count = names.len();
    let names = names.drain(..).take(SHOWN);
    lines.extend(names.map(|name| format!("    {name}")));
    more(lines, count);
}
