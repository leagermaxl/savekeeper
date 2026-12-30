//! How the installation of programs ended (SPEC-13 §4.5, §4.7).

use serde::Serialize;
use sk_restore::{ProgramOutcome, RestoreErrorCode, RestoreReport, RestoreStatus, StepStatus};
use specta::Type;

use super::errors;
use crate::error::CmdError;

/// What came of an installation. What is installed stays, whatever the outcome is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ProgramsInstalledDto {
    /// How it ended.
    pub outcome: InstallOutcome,
    /// Why nothing could be installed, or why it could not go on; only with
    /// [`InstallOutcome::Failed`].
    pub error: Option<CmdError>,
    /// Programs that are there now, also those that were there before: «40 of 42».
    pub installed: u32,
    /// The chosen programs, in the order of their installation.
    pub programs: Vec<InstalledProgramDto>,
}

/// How an installation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum InstallOutcome {
    /// Every program was tried.
    Finished,
    /// The user stopped it.
    Cancelled,
    /// It could not go on, or could not even begin.
    Failed,
}

/// What came of one program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct InstalledProgramDto {
    /// `PackageIdentifier`.
    pub id: String,
    /// How it ended.
    pub result: ProgramResultDto,
    /// Exit code of winget if it failed: `0x8A150034`.
    pub code: Option<String>,
    /// The last words of winget if it failed, in the language of Windows.
    pub message: Option<String>,
}

/// How the installation of one program ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProgramResultDto {
    /// It is installed now.
    Installed,
    /// It was there before; nothing was done.
    AlreadyInstalled,
    /// It is not installed.
    Failed,
    /// The user stopped it in the middle: a part of it may be there.
    Cancelled,
    /// Its turn did not come.
    NotTried,
}

impl ProgramsInstalledDto {
    /// Nothing was started: because of `error`, or the user stopped it.
    pub fn not_started(programs: &[String], error: Option<CmdError>) -> Self {
        Self {
            outcome: match error {
                Some(_) => InstallOutcome::Failed,
                None => InstallOutcome::Cancelled,
            },
            error,
            installed: 0,
            programs: programs
                .iter()
                .map(|id| InstalledProgramDto {
                    id: id.clone(),
                    result: ProgramResultDto::NotTried,
                    code: None,
                    message: None,
                })
                .collect(),
        }
    }

    /// What the restore of the programs alone has reported.
    pub fn new(report: &RestoreReport) -> Self {
        let programs: Vec<_> = report
            .programs
            .iter()
            .map(|program| {
                let mut errors = report.errors.iter();
                let error = errors.find(|error| error.target.as_ref() == Some(&program.id));
                let message = error.map(|error| error.message.clone());
                InstalledProgramDto {
                    id: program.id.clone(),
                    result: program.result.into(),
                    code: program.code.clone(),
                    message: message.filter(|message| !message.is_empty()),
                }
            })
            .collect();
        let is_there = |program: &&InstalledProgramDto| {
            matches!(
                program.result,
                ProgramResultDto::Installed | ProgramResultDto::AlreadyInstalled
            )
        };
        let installed = programs.iter().filter(is_there).count();
        let error = problem(report);
        Self {
            outcome: match (report.status, &error) {
                (RestoreStatus::Cancelled, _) => InstallOutcome::Cancelled,
                (_, Some(_)) => InstallOutcome::Failed,
                (_, None) => InstallOutcome::Finished,
            },
            error,
            installed: u32::try_from(installed).unwrap_or(u32::MAX),
            programs,
        }
    }
}

/// Why the step did not get to its end.
fn problem(report: &RestoreReport) -> Option<CmdError> {
    match report.status {
        RestoreStatus::Cancelled => return None,
        RestoreStatus::Interrupted | RestoreStatus::Running => {
            let issue = report.interrupted_by.as_ref();
            return Some(match issue.map(|issue| issue.code) {
                Some(RestoreErrorCode::BackupUnavailable) => CmdError::new("restore_backup_gone"),
                _ => errors::journal(issue.map_or("", |issue| &issue.message)),
            });
        }
        RestoreStatus::Finished => {}
    }
    if report.steps.programs == StepStatus::Done {
        return None;
    }
    let has = |code| report.not_restored.iter().any(|it| it.code == code);
    let is_damaged = has(RestoreErrorCode::Corrupted) || has(RestoreErrorCode::MissingInArchive);
    Some(match report.steps.programs {
        StepStatus::Unavailable if has(RestoreErrorCode::WingetOutdated) => {
            CmdError::new("winget_outdated")
        }
        StepStatus::Unavailable => CmdError::new("winget_missing"),
        _ if is_damaged => CmdError::new("restore_programs_damaged"),
        _ => CmdError::new("winget_list_failed"),
    })
}

impl From<ProgramOutcome> for ProgramResultDto {
    fn from(outcome: ProgramOutcome) -> Self {
        match outcome {
            ProgramOutcome::Installed => Self::Installed,
            ProgramOutcome::AlreadyInstalled => Self::AlreadyInstalled,
            ProgramOutcome::Failed => Self::Failed,
            ProgramOutcome::Cancelled => Self::Cancelled,
            ProgramOutcome::NotTried => Self::NotTried,
        }
    }
}

#[cfg(test)]
#[path = "programs_tests.rs"]
pub mod tests;
