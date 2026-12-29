//! What `restore` says at its end.

use std::path::{Path, PathBuf};

use indicatif::HumanBytes;
use sk_core::env::Environment;
use sk_core::model::FindingId;
use sk_core::template::PathTemplate;
use sk_engine::PreparedRestore;
use sk_restore::{
    ConflictStrategy, JournalAction, JournalRecord, JournalStatus, NotRestored, ProgramOutcome,
    RestoreErrorCode, RestoreIssue, RestoreLog, RestoreReport, StepStatus, UnsavedReason,
    WifiOutcome,
};

use super::plan_text::{manual, push_some, unsaved_text, SHOWN};

/// Path of the report in the data folder.
pub(super) fn report_path(report: &RestoreReport, data_dir: &Path) -> PathBuf {
    journal_path(report, data_dir).with_extension("json")
}

fn journal_path(report: &RestoreReport, data_dir: &Path) -> PathBuf {
    let mut path = data_dir.to_path_buf();
    path.extend(report.journal_path.split('/'));
    path
}

/// Whether all that was asked for is back. What the other computer did not have is not a
/// problem, and neither is a file that the strategy leaves.
pub(super) fn is_clean(report: &RestoreReport, strategy: ConflictStrategy) -> bool {
    let steps = &report.steps;
    let steps = [
        steps.programs,
        steps.files,
        steps.registry,
        steps.wifi,
        steps.drivers,
    ];
    // Why something was not saved is in `not_restored`.
    let is_done = |status: &StepStatus| {
        matches!(
            status,
            StepStatus::Skipped | StepStatus::Done | StepStatus::NotSaved
        )
    };
    let was_there = |reason| reason == Some(UnsavedReason::Unavailable);
    let is_wanted = matches!(
        strategy,
        ConflictStrategy::Overwrite | ConflictStrategy::Rename
    );
    steps.iter().all(is_done)
        && (report.not_restored.iter()).all(|missing| was_there(missing.not_saved_reason))
        && (report.errors.iter()).all(|issue| was_there(issue.not_saved_reason))
        && report.files.without_metadata == 0
        && !(is_wanted && report.files.skipped > 0)
}

/// The report in words.
pub(super) fn result(
    report: &RestoreReport,
    prepared: &PreparedRestore,
    data_dir: &Path,
) -> Vec<String> {
    let mut lines = steps(report);
    let title = |id: &FindingId| {
        let mut findings = prepared.backup().manifest.findings.iter();
        let finding = findings.find(|finding| finding.id == *id);
        finding.map_or_else(|| id.as_str().to_owned(), |f| format!("\"{}\"", f.title))
    };
    if !report.not_restored.is_empty() {
        lines.push("Not restored:".to_owned());
        let missing = report.not_restored.iter();
        push_some(
            &mut lines,
            &mut missing
                .map(|m| not_restored(m, &title(&m.finding_id)))
                .collect(),
        );
    }
    // These have nothing to add.
    let mut errors: Vec<String> = (report.errors.iter())
        .filter(|issue| issue.not_saved_reason.is_none())
        .map(|issue| issue_text(issue, prepared.env()))
        .collect();
    if !errors.is_empty() {
        lines.push("Errors:".to_owned());
        if errors.len() > SHOWN {
            errors.truncate(SHOWN);
            errors.push("the others are in the report".to_owned());
        }
        lines.extend(errors.into_iter().map(|error| format!("    {error}")));
    }
    if !report.links.is_empty() {
        lines.push("Links are not made again:".to_owned());
        let links = report.links.iter();
        let link = |to: Option<&String>| to.map_or_else(String::new, |to| format!(" -> {to}"));
        push_some(
            &mut lines,
            &mut links
                .map(|l| {
                    let place = real_path(&l.target, prepared.env());
                    format!("{place}{}", link(l.link_target.as_ref()))
                })
                .collect(),
        );
    }
    if report.reboot_required {
        lines.push("Restart the computer to use the drivers.".to_owned());
    }
    for folder in &report.restore_backup_dirs {
        let folder = real_path(folder, prepared.env());
        lines.push(format!("The replaced files are in {folder}"));
    }
    lines.push(format!(
        "Report: {}",
        report_path(report, data_dir).display()
    ));
    lines.push(format!(
        "Journal: {}",
        journal_path(report, data_dir).display()
    ));
    let log = RestoreLog::read(data_dir, report.restore_id);
    let records = log.as_ref().ok().map(|log| log.records.as_slice());
    lines.push(undo(records).to_owned());
    lines
}

fn steps(report: &RestoreReport) -> Vec<String> {
    let mut lines = Vec::new();
    let steps = &report.steps;
    if steps.programs != StepStatus::Skipped {
        lines.push(format!("Programs: {}", step(steps.programs)));
        let program = |program: &sk_restore::ProgramResult| {
            let code = program.code.as_ref();
            let code = code.map_or_else(String::new, |code| format!(" ({code})"));
            format!("  {}: {}{code}", program.id, program_text(program.result))
        };
        lines.extend(report.programs.iter().map(program));
        lines.extend(manual(&report.programs_manual));
    }
    if steps.files != StepStatus::Skipped {
        lines.push(format!("Files: {}", step(steps.files)));
        let files = &report.files;
        let written = files.created + files.overwritten + files.renamed;
        let mut parts = vec![format!(
            "{written} written, {}",
            HumanBytes(files.written_bytes)
        )];
        parts.extend(counts(&[
            (files.overwritten, "of them replaced a file"),
            (files.renamed, "of them have another name"),
            (files.identical, "were the same already"),
            (files.skipped, "NOT written, something else is there"),
            (files.failed, "FAILED"),
            (files.not_tried, "not tried"),
            (
                files.without_metadata,
                "written without their times or attributes",
            ),
        ]));
        lines.push(format!("  {}", parts.join("; ")));
    }
    if steps.registry != StepStatus::Skipped {
        lines.push(format!("Registry: {}", step(steps.registry)));
        let keys = &report.registry;
        let parts = counts(&[
            (keys.imported, "keys restored"),
            (keys.identical, "were the same already"),
            (keys.failed, "FAILED"),
            (keys.not_tried, "not tried"),
        ]);
        if !parts.is_empty() {
            lines.push(format!("  {}", parts.join("; ")));
        }
    }
    if steps.wifi != StepStatus::Skipped {
        lines.push(format!("Wi-Fi: {}", step(steps.wifi)));
        let network = |wifi: &sk_restore::WifiResult| {
            let text = match wifi.result {
                WifiOutcome::Added => "added",
                WifiOutcome::AlreadyThere => "was here already and stays as it was",
                WifiOutcome::Failed => "FAILED",
                WifiOutcome::Unknown => "interrupted, it may be added or not",
                WifiOutcome::NotTried => "not tried",
            };
            format!("  \"{}\": {text}", wifi.name)
        };
        lines.extend(report.wifi.iter().map(network));
    }
    if steps.drivers != StepStatus::Skipped {
        lines.push(format!("Drivers: {}", step(steps.drivers)));
        if let Some(drivers) = &report.drivers {
            // After an error it is not known how far it got.
            let given = match steps.drivers {
                StepStatus::Done => "packages given to Windows",
                _ => "packages, which Windows may have got or not",
            };
            let mut parts = vec![format!("{} {given}", drivers.packages)];
            parts.extend(drivers.added.map(|added| format!("{added} added")));
            parts.extend(counts(&[(drivers.damaged, "left out as damaged")]));
            lines.push(format!("  {}", parts.join("; ")));
        }
    }
    lines
}

fn counts(counts: &[(u64, &str)]) -> Vec<String> {
    let counts = counts.iter().filter(|(count, _)| *count > 0);
    counts
        .map(|(count, text)| format!("{count} {text}"))
        .collect()
}

fn step(status: StepStatus) -> &'static str {
    match status {
        StepStatus::Skipped => "not requested",
        StepStatus::NotRun => "not started",
        StepStatus::Done => "done",
        StepStatus::Cancelled => "cancelled",
        StepStatus::Failed => "FAILED",
        StepStatus::Unavailable => "not possible on this computer",
        StepStatus::ElevationDenied => "administrator rights were not given",
        StepStatus::NotSaved => "nothing in the backup",
        _ => "unknown",
    }
}

fn program_text(result: ProgramOutcome) -> &'static str {
    match result {
        ProgramOutcome::Installed => "installed",
        ProgramOutcome::AlreadyInstalled => "was installed already",
        ProgramOutcome::Failed => "FAILED, a part of it may be done",
        ProgramOutcome::Cancelled => "cancelled, a part of it may be done",
        ProgramOutcome::NotTried => "not tried",
    }
}

fn not_restored(missing: &NotRestored, title: &str) -> String {
    let mut text = format!("{title}: ");
    if missing.files > 0 {
        text.push_str(&format!("{} files: ", missing.files));
    }
    text.push_str(match missing.not_saved_reason {
        Some(reason) => unsaved_text(reason),
        None => code_text(missing.code),
    });
    if !missing.processes.is_empty() {
        text.push_str(&format!(" (close {})", missing.processes.join(", ")));
    }
    text
}

fn issue_text(issue: &RestoreIssue, env: &Environment) -> String {
    let mut text = code_text(issue.code).to_owned();
    let place = issue.target.as_deref().filter(|target| !target.is_empty());
    if let Some(place) = place.map(|target| real_path(target, env)) {
        text = format!("{place}: {text}");
    } else if let Some(entry) = &issue.entry {
        text = format!("{entry}: {text}");
    }
    if !issue.message.is_empty() {
        text.push_str(&format!(": {}", issue.message));
    }
    let holders = issue.processes.iter();
    let holders: Vec<String> = holders.map(|p| format!("{} ({})", p.name, p.pid)).collect();
    if !holders.is_empty() {
        text.push_str(&format!("; held by {}", holders.join(", ")));
    }
    text
}

/// Why the restore could not go on.
pub(super) fn interrupted(report: &RestoreReport, env: &Environment) -> String {
    let issue = report.interrupted_by.as_ref();
    issue.map_or_else(|| "unknown reason".to_owned(), |i| issue_text(i, env))
}

fn code_text(code: RestoreErrorCode) -> &'static str {
    use RestoreErrorCode as Code;
    match code {
        Code::Corrupted => "damaged in the backup",
        Code::MissingInArchive => "missing in the backup",
        Code::NotSaved => "not in the backup",
        Code::ProtectedLocation => "SaveKeeper does not write to this place",
        Code::ForeignHive => "only keys of HKEY_CURRENT_USER are restored",
        Code::InvalidPath => "the path cannot be used here",
        Code::Unresolved => "this computer has no place for it",
        Code::Cancelled => "the restore was stopped before",
        Code::Locked => "another program holds it",
        Code::AppRunning => "its program is running",
        Code::AccessDenied => "access is denied",
        Code::InsufficientSpace => "not enough free space",
        Code::BackupCopyFailed => "the present one could not be saved, so it was not replaced",
        Code::OldFileMoved => {
            "the old file is moved away, and the new one could not take its place; the journal \
             has the path of the old one"
        }
        Code::OldFileMissing => "the saved old file is gone",
        Code::CloudOnly => "the file is only in the cloud",
        Code::RegistryDisabled => "a policy of this computer forbids it",
        Code::RegistryToolMissing => "there is no reg.exe",
        Code::RegistryImportFailed => "reg.exe has failed, a part of the values may be set",
        Code::RegistryTimeout => "reg.exe took too long, a part of the values may be set",
        Code::WingetMissing => {
            "winget is not installed; get \"App Installer\" from the Microsoft Store"
        }
        Code::WingetOutdated => {
            "winget is too old; update \"App Installer\" from the Microsoft Store"
        }
        Code::InstalledListFailed => {
            "winget did not list the installed programs, so none was installed"
        }
        Code::ProgramInstallFailed => "winget did not install it",
        Code::WifiUnavailable => "there is no Wi-Fi adapter, or its service does not run",
        Code::WifiAddFailed => "netsh did not add the network",
        Code::DriverInstallFailed => "pnputil has failed, a part of the drivers may be installed",
        Code::ElevationDenied => "administrator rights were not given",
        Code::ToolTimeout => "a program of Windows took too long, a part of its work may be done",
        Code::ToolMissing => "a program of Windows could not be started",
        Code::TempNotRemoved => {
            "a temporary copy of a file of the backup could not be deleted; it is in the folder \
             `work` next to the report"
        }
        Code::BackupUnavailable => "the backup cannot be read any more",
        Code::JournalFailed => "the journal cannot be written",
        Code::Io => "an error of Windows",
        _ => "unknown error",
    }
}

/// What can be undone, by the records of the journal; `None` if it cannot be read. A record is
/// written before its change, and stays `pending` if the change may have been made in part. So
/// without such records nothing was changed, whatever the numbers of the report say.
pub(super) fn undo(records: Option<&[JournalRecord]>) -> &'static str {
    use JournalAction as Action;
    let Some(records) = records else {
        return "Undo: not known, the journal cannot be read. A part of the restore may be done";
    };
    let has = |actions: &[Action]| {
        let mut records = records.iter();
        records.any(|r| r.status != JournalStatus::Failed && actions.contains(&r.action))
    };
    let can_undo = has(&[
        Action::CreateDir,
        Action::Create,
        Action::Overwrite,
        Action::Rename,
        Action::ImportRegistry,
    ]);
    let stays = has(&[
        Action::InstallProgram,
        Action::AddWifi,
        Action::InstallDrivers,
    ]);
    match (can_undo, stays) {
        (true, false) => {
            "Undo: possible with this journal, but this program has no command for it yet; keep \
             the report and the journal"
        }
        (true, true) => {
            "Undo: possible for files and registry keys with this journal, but this program has \
             no command for it yet; keep the report and the journal. Programs, Wi-Fi networks \
             and drivers stay"
        }
        (false, true) => "Undo: not possible for programs, Wi-Fi networks and drivers",
        (false, false) => "Undo: nothing was changed",
    }
}

/// The folder of `{HOME}\x`; `text` itself if it is not a template.
fn real_path(text: &str, env: &Environment) -> String {
    let Ok(template) = PathTemplate::parse(text) else {
        return text.to_owned();
    };
    let paths = template.resolve(env, &Default::default());
    paths
        .first()
        .map_or_else(|| text.to_owned(), |path| path.display().to_string())
}
