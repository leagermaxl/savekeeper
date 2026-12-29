//! Installs programs with winget (SPEC-13 FR-13-10, §4.5).
//!
//! winget is started once for every package, so its exit code tells the result. Its text is
//! translated and only shows the progress.

use std::collections::BTreeSet;

use sk_core::events::{Event, InstallStage};
use sk_system::{CmdOutput, ExportError, WingetError};

use super::super::journal::JournalAction;
use super::super::report::{RestoreErrorCode, StepStatus};
use super::super::retry::code_of;
use super::super::stop::Stop;
use super::access::Installer;
use super::results::{ProgramOutcome, ProgramResult};
use super::{tool_code, Item, Step};
use crate::plan::{PlannedProgram, ProgramsPlan};

/// Lines at the end of the output of winget that go to the report.
const SHOWN_LINES: usize = 3;
const SHOWN_CHARS: usize = 500;

/// A package that winget did not install.
struct Failed {
    /// Index in `report.programs`.
    index: usize,
    code: RestoreErrorCode,
    message: String,
}

impl Step<'_> {
    /// Installs the selected programs of `plan`.
    pub fn programs(&mut self, plan: &ProgramsPlan) -> Result<StepStatus, Stop> {
        self.report.programs_manual.clone_from(&plan.manual);
        for list in &plan.damaged {
            let item = Item {
                finding: &list.finding,
                entry: Some(&list.archive_path),
                target: "",
            };
            self.fail(item, list.problem.into(), "the list cannot be used");
        }
        let selected: Vec<&PlannedProgram> = plan.packages.iter().filter(|p| p.selected).collect();
        self.report.programs = selected
            .iter()
            .map(|program| ProgramResult {
                id: program.package.as_str().to_owned(),
                result: ProgramOutcome::NotTried,
                code: None,
            })
            .collect();
        if plan.damaged.iter().any(|list| list.has_packages) {
            return Ok(StepStatus::Failed);
        }
        if selected.is_empty() {
            return Ok(StepStatus::Done);
        }
        self.check_cancel()
            .and_then(|()| self.install_all(plan, &selected))
            .inspect_err(|stop| self.skip_programs(plan, stop.code()))
    }

    /// Notes that the programs without a result were not tried.
    pub fn skip_programs(&mut self, plan: &ProgramsPlan, code: RestoreErrorCode) {
        self.report.add_not_restored(&plan.finding, code);
    }

    fn install_all(
        &mut self,
        plan: &ProgramsPlan,
        selected: &[&PlannedProgram],
    ) -> Result<StepStatus, Stop> {
        let winget = match self.access.winget(self.ctx.env) {
            Ok(winget) => winget,
            Err(e) => {
                let code = match e {
                    WingetError::Missing => RestoreErrorCode::WingetMissing,
                    WingetError::Outdated => RestoreErrorCode::WingetOutdated,
                };
                self.skip_programs(plan, code);
                return Ok(StepStatus::Unavailable);
            }
        };
        // Without the list winget could replace a program that is here with a newer version.
        let before = match self.installed(winget.as_ref(), "before.json")? {
            Ok(before) => before,
            Err(e) => {
                let code = match e {
                    ExportError::Timeout => RestoreErrorCode::ToolTimeout,
                    _ => RestoreErrorCode::InstalledListFailed,
                };
                let message = format!("winget export: {e}");
                self.fail(item(plan, ""), code, &message);
                return Ok(StepStatus::Failed);
            }
        };
        let mut failed: Vec<Failed> = Vec::new();
        for (index, program) in selected.iter().enumerate() {
            self.check_cancel()?;
            let id = program.package.as_str();
            if before.contains(&id.to_lowercase()) {
                self.program_result(index, ProgramOutcome::AlreadyInstalled);
                self.stage(id, InstallStage::AlreadyInstalled);
                continue;
            }
            match self.install(winget.as_ref(), plan, program, index) {
                Ok(None) => self.stage(id, InstallStage::Installed),
                Ok(Some((code, message))) => {
                    self.stage(id, InstallStage::Failed);
                    failed.push(Failed {
                        index,
                        code,
                        message,
                    });
                }
                Err(stop) => {
                    self.report_failed(plan, selected, failed);
                    return Err(stop);
                }
            }
        }
        if !failed.is_empty() && !self.ctx.cancel.is_cancelled() {
            // Such as an installer that asks for a restart: winget calls that a failure.
            let after = self.installed(winget.as_ref(), "after.json");
            let after = after.ok().and_then(Result::ok).unwrap_or_default();
            failed.retain(|failure| {
                let id = selected[failure.index].package.as_str();
                let is_here = after.contains(&id.to_lowercase());
                if is_here {
                    self.program_result(failure.index, ProgramOutcome::Installed);
                    self.stage(id, InstallStage::Installed);
                }
                !is_here
            });
        }
        self.report_failed(plan, selected, failed);
        Ok(StepStatus::Done)
    }

    /// Installs one program; the reason if it is not installed.
    fn install(
        &mut self,
        winget: &dyn Installer,
        plan: &ProgramsPlan,
        program: &PlannedProgram,
        index: usize,
    ) -> Result<Option<(RestoreErrorCode, String)>, Stop> {
        let package = &program.package;
        let name = format!("program-{}.json", index + 1);
        let file = match self.work.file(&name, &package.import_file()) {
            Ok(file) => file,
            Err(e) => {
                self.program_result(index, ProgramOutcome::Failed);
                return Ok(Some((code_of(&e), e.to_string())));
            }
        };
        let record = self.start(JournalAction::InstallProgram, item(plan, package.as_str()))?;
        self.stage(package.as_str(), InstallStage::Started);
        let events = self.ctx.events.clone();
        let on_stage = |stage| {
            let id = package.as_str().to_owned();
            let _ = events.send(Event::ProgramInstall { id, stage });
        };
        let result = winget.install(package, file.path(), &on_stage, &self.ctx.cancel);
        drop(file);
        // The result comes before the journal, which may end the restore.
        self.program_result(
            index,
            match &result {
                Ok(output) if output.code == 0 => ProgramOutcome::Installed,
                Err(ExportError::Cancelled) => ProgramOutcome::Cancelled,
                _ => ProgramOutcome::Failed,
            },
        );
        match result {
            Ok(output) if output.code == 0 => {
                self.done(record)?;
                Ok(None)
            }
            Ok(output) => {
                let code = format!("{:#010X}", output.code);
                let message = format!("winget: {code} {}", end_of(&output));
                if let Some(result) = self.report.programs.get_mut(index) {
                    result.code = Some(code);
                }
                // The record stays `pending`: an installer may have done a part of its work.
                Ok(Some((RestoreErrorCode::ProgramInstallFailed, message)))
            }
            Err(ExportError::Cancelled) => Err(Stop::Cancelled),
            Err(e) => {
                let code = tool_code(&e, RestoreErrorCode::ProgramInstallFailed);
                if code == RestoreErrorCode::ToolMissing {
                    self.unchanged(record, Some(code))?;
                }
                Ok(Some((code, e.to_string())))
            }
        }
    }

    /// The installed packages; the inner error if winget does not tell.
    fn installed(
        &mut self,
        winget: &dyn Installer,
        name: &str,
    ) -> Result<Result<BTreeSet<String>, ExportError>, Stop> {
        let list = match self.work.folder() {
            Ok(folder) => folder.join(name),
            Err(e) => return Ok(Err(e.into())),
        };
        match winget.installed(&list, &self.ctx.cancel) {
            Err(ExportError::Cancelled) => Err(Stop::Cancelled),
            installed => Ok(installed),
        }
    }

    fn report_failed(
        &mut self,
        plan: &ProgramsPlan,
        selected: &[&PlannedProgram],
        failed: Vec<Failed>,
    ) {
        for failure in failed {
            let id = selected[failure.index].package.as_str();
            self.fail(item(plan, id), failure.code, &failure.message);
        }
    }

    fn program_result(&mut self, index: usize, result: ProgramOutcome) {
        if let Some(program) = self.report.programs.get_mut(index) {
            program.result = result;
            if result == ProgramOutcome::Installed {
                program.code = None;
            }
        }
    }

    fn stage(&self, id: &str, stage: InstallStage) {
        let id = id.to_owned();
        // Nobody listening is not an error.
        let _ = self.ctx.events.send(Event::ProgramInstall { id, stage });
    }
}

fn item<'a>(plan: &'a ProgramsPlan, id: &'a str) -> Item<'a> {
    Item {
        finding: &plan.finding,
        entry: Some(&plan.archive_path),
        target: id,
    }
}

/// The last lines of winget, which tell the reason in the language of the user.
fn end_of(output: &CmdOutput) -> String {
    let lines = output.stdout.lines().chain(output.stderr.lines());
    let lines: Vec<&str> = lines
        .map(str::trim)
        .filter(|line| line.contains(char::is_alphabetic))
        .collect();
    let end = lines[lines.len().saturating_sub(SHOWN_LINES)..].join(" ");
    end.chars().take(SHOWN_CHARS).collect()
}
