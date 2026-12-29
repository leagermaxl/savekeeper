//! One restore: its journal, its report and its steps, one after another (SPEC-13 FR-13-13).

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use sk_core::env::KnownFolder;
use sk_core::events::{Event, RestorePhase};
use sk_core::path::to_extended;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask, ElevationError};
use time::OffsetDateTime;
use uuid::Uuid;

use super::files::FilePhase;
use super::journal::{Journal, RESTORES};
use super::old_files::OldFiles;
use super::outcome;
use super::registry::files::RegFiles;
use super::registry::RegistryPhase;
use super::report::{
    self, FileCounts, RegistryCounts, RestoreErrorCode, RestoreReport, RestoreStatus, StepResults,
    StepStatus,
};
use super::stop::Stop;
use super::system::drivers::{Given, Prepared};
use super::system::work::{self, Work};
use super::system::Step;
use super::{ApplySteps, RestoreContext, SyncFile, Tools};
use crate::{OpenedBackup, RestoreError, RestorePlan};

/// A restore that has begun.
pub(super) struct Run<'a> {
    backup: &'a OpenedBackup,
    plan: &'a RestorePlan,
    steps: ApplySteps,
    ctx: &'a RestoreContext<'a>,
    id: Uuid,
    report: RestoreReport,
    report_path: PathBuf,
    journal: Journal,
    work: Work,
    stop: Option<Stop>,
    /// The drivers that the elevation broker installs.
    drivers: Option<Given>,
}

impl<'a> Run<'a> {
    /// Creates the journal and the report. An error means that nothing was changed.
    pub fn start(
        backup: &'a OpenedBackup,
        plan: &'a RestorePlan,
        steps: ApplySteps,
        ctx: &'a RestoreContext<'a>,
        tools: &Tools<'_>,
    ) -> Result<Self, RestoreError> {
        let id = Uuid::new_v4();
        let requested = |step: bool| match step {
            true => StepStatus::NotRun,
            false => StepStatus::Skipped,
        };
        let report = RestoreReport {
            restore_id: id,
            backup_id: backup.manifest.backup_id,
            owner: ctx.env.owner_tag(),
            owner_names: report::names_tag(ctx.env),
            status: RestoreStatus::Running,
            started_at: OffsetDateTime::now_utc(),
            finished_at: None,
            steps: StepResults {
                programs: requested(steps.programs),
                files: requested(steps.files),
                registry: requested(steps.registry),
                wifi: requested(steps.wifi),
                drivers: requested(steps.drivers),
            },
            files: FileCounts::default(),
            registry: RegistryCounts::default(),
            journal_path: format!("{RESTORES}/{id}.jsonl"),
            restore_backup_dirs: Vec::new(),
            not_restored: Vec::new(),
            errors: Vec::new(),
            links: Vec::new(),
            programs: Vec::new(),
            programs_manual: Vec::new(),
            wifi: Vec::new(),
            drivers: None,
            reboot_required: false,
            interrupted_by: None,
            rollback: None,
            registry_rollback: None,
            registry_kept_changed: Vec::new(),
        };

        let dir = ctx.data_dir.join(RESTORES);
        fs::create_dir_all(to_extended(&dir)).map_err(|e| journal_error(&dir, e))?;
        work::remove_leftovers(ctx.data_dir);
        let journal_path = dir.join(format!("{id}.jsonl"));
        let journal = (tools.create_journal)(&journal_path)
            .map(Journal::new)
            .map_err(|e| journal_error(&journal_path, e))?;
        let report_path = dir.join(format!("{id}.json"));
        // Without an end: this is what a crash leaves.
        write_report(&report_path, &report, tools.sync)
            .map_err(|e| journal_error(&report_path, e))?;
        Ok(Self {
            backup,
            plan,
            steps,
            ctx,
            id,
            report,
            report_path,
            journal,
            work: Work::new(ctx.data_dir, id),
            stop: None,
            drivers: None,
        })
    }

    /// Runs all steps up to the drivers and prepares these. A returned task is for the elevation
    /// broker, its result for [`after_elevation`](Self::after_elevation).
    pub fn before_elevation(&mut self, tools: &Tools<'_>) -> Option<ElevatedTask> {
        if self.steps.programs {
            self.phase(RestorePhase::Programs);
            self.programs(tools);
        }
        if self.steps.files {
            self.phase(RestorePhase::Files);
            self.files(tools);
        }
        if self.steps.registry {
            self.phase(RestorePhase::Registry);
            self.registry(tools);
        }
        if self.steps.wifi {
            self.phase(RestorePhase::Wifi);
            self.wifi(tools);
        }
        if !self.steps.drivers {
            return None;
        }
        self.phase(RestorePhase::Drivers);
        self.prepare_drivers(tools)
    }

    /// Reports the start of a step, unless an earlier one has ended the restore.
    fn phase(&self, phase: RestorePhase) {
        if self.stop.is_none() {
            // Nobody listening is not an error.
            let _ = self.ctx.events.send(Event::RestorePhaseStarted { phase });
        }
    }

    fn programs(&mut self, tools: &Tools<'_>) {
        let is_missing = self.report_unsaved(&["winget"]);
        let is_missing =
            self.report_unsaved(&["programs"]) && self.plan.programs.is_none() || is_missing;
        let result = match &self.plan.programs {
            Some(plan) => self.step(tools, |step| step.programs(plan)),
            None => Ok(StepStatus::Done),
        };
        self.report.steps.programs = done_or_missing(self.status(result), is_missing);
    }

    /// Reports the exports of `exporters` that are not in the backup, also after a stop.
    /// `false` if there are none.
    fn report_unsaved(&mut self, exporters: &[&str]) -> bool {
        let unsaved = self.plan.unsaved.iter();
        let mut is_missing = false;
        for export in unsaved.filter(|e| exporters.contains(&e.exporter_id.as_str())) {
            is_missing = true;
            self.report.add_not_saved(&export.finding, export.reason);
        }
        is_missing
    }

    fn files(&mut self, tools: &Tools<'_>) {
        let journal = self.take_journal();
        let home = self.ctx.env.known_folder(KnownFolder::Home);
        let stamp = stamp(self.report.started_at);
        let old_files = OldFiles::new(tools.volume_of, tools.create_dir, home, stamp);
        let (backup, ctx) = (self.backup, self.ctx);
        let mut phase = FilePhase::new(backup, self.plan, ctx, tools, journal, old_files, self.id);
        let result = match &self.stop {
            Some(stop) => {
                phase.skip(stop);
                None
            }
            None => Some(phase.run()),
        };
        self.journal = phase.finish(&mut self.report);
        if let Some(result) = result {
            self.report.steps.files = self.status(result.map(|()| StepStatus::Done));
        }
    }

    fn registry(&mut self, tools: &Tools<'_>) {
        let journal = self.take_journal();
        let mut phase = RegistryPhase {
            backup: self.backup,
            ctx: self.ctx,
            access: tools.registry,
            sync: tools.sync,
            files: RegFiles::new(self.ctx.data_dir, self.id),
            journal,
            counts: RegistryCounts::default(),
            not_restored: Vec::new(),
            errors: Vec::new(),
        };
        let result = phase.run(self.plan, self.stop.as_ref());
        self.journal = phase.finish(&mut self.report);
        if self.stop.is_none() {
            self.report.steps.registry = self.status(result.map(|()| StepStatus::Done));
        }
    }

    fn wifi(&mut self, tools: &Tools<'_>) {
        let is_missing = self.report_unsaved(&["wifi"]);
        let plan = &self.plan.wifi;
        if let Some(code) = self.stop.as_ref().map(Stop::code) {
            self.step(tools, |step| step.skip_wifi(plan, code));
            return;
        }
        let result = self.step(tools, |step| step.wifi(plan));
        let status = self.status(result);
        self.report.steps.wifi = done_or_missing(status, is_missing && plan.is_empty());
    }

    fn prepare_drivers(&mut self, tools: &Tools<'_>) -> Option<ElevatedTask> {
        let is_missing = self.report_unsaved(&["drivers"]);
        let Some(plan) = &self.plan.drivers else {
            if self.stop.is_none() {
                self.report.steps.drivers = done_or_missing(StepStatus::Done, is_missing);
            }
            return None;
        };
        if let Some(code) = self.stop.as_ref().map(Stop::code) {
            self.report.add_not_restored(&plan.finding, code);
            return None;
        }
        match self.step(tools, |step| step.prepare_drivers(plan, tools.volume_of)) {
            Ok(Ok(Prepared { task, given })) => {
                self.drivers = Some(given);
                Some(task)
            }
            Ok(Err(status)) => {
                self.report.steps.drivers = status;
                None
            }
            Err(stop) => {
                self.report.steps.drivers = self.status(Err(stop));
                None
            }
        }
    }

    /// Takes the result of the task from [`before_elevation`](Self::before_elevation).
    pub fn after_elevation(
        &mut self,
        result: Result<ElevatedOutcome, ElevationError>,
        tools: &Tools<'_>,
    ) {
        let (Some(plan), Some(given)) = (&self.plan.drivers, self.drivers.take()) else {
            return;
        };
        let result = self.step(tools, |step| step.finish_drivers(plan, given, result));
        self.report.steps.drivers = self.status(result);
    }

    fn step<T>(&mut self, tools: &Tools<'_>, run: impl FnOnce(&mut Step<'_>) -> T) -> T {
        run(&mut Step {
            backup: self.backup,
            ctx: self.ctx,
            access: tools.system,
            work: &mut self.work,
            journal: &mut self.journal,
            report: &mut self.report,
        })
    }

    /// The phases of files and registry keys own the journal, and give it back.
    fn take_journal(&mut self) -> Journal {
        std::mem::replace(&mut self.journal, Journal::closed())
    }

    /// The status of a step that has run; a stop ends the restore.
    fn status(&mut self, result: Result<StepStatus, Stop>) -> StepStatus {
        match result {
            Ok(status) => status,
            Err(stop) => {
                let status = match stop {
                    Stop::Cancelled => StepStatus::Cancelled,
                    Stop::Backup(_) | Stop::Journal(_) => StepStatus::Failed,
                };
                self.stop = Some(stop);
                status
            }
        }
    }

    /// Removes the temporary files and writes the report.
    pub fn finish(mut self, tools: &Tools<'_>) -> RestoreReport {
        if let Err(e) = self.work.remove() {
            let issue = outcome::issue(self.ctx.env, RestoreErrorCode::TempNotRemoved, &e);
            self.report.add_error(issue);
        }
        let mut report = self.report;
        report.status = match self.stop {
            None => RestoreStatus::Finished,
            Some(Stop::Cancelled) => RestoreStatus::Cancelled,
            Some(Stop::Backup(_) | Stop::Journal(_)) => RestoreStatus::Interrupted,
        };
        report.interrupted_by = self.stop.and_then(|stop| stop.issue(self.ctx.env));
        report.finished_at = Some(OffsetDateTime::now_utc());
        if let Err(e) = write_report(&self.report_path, &report, tools.sync) {
            // The files are restored, and the journal has them.
            report.status = RestoreStatus::Interrupted;
            let issue = report.interrupted_by.take();
            report.interrupted_by = issue.or_else(|| Stop::Journal(e).issue(self.ctx.env));
        }
        report
    }
}

/// A step with nothing to do is not done if the backup should have had something for it.
fn done_or_missing(status: StepStatus, is_missing: bool) -> StepStatus {
    match status {
        StepStatus::Done if is_missing => StepStatus::NotSaved,
        status => status,
    }
}

/// Replaces the report as a whole, so that a crash or a power loss leaves the old or the new
/// one: the journal is of no use without it.
pub(super) fn write_report(
    path: &Path,
    report: &RestoreReport,
    sync: SyncFile<'_>,
) -> io::Result<()> {
    let temp = path.with_extension("json.tmp");
    let mut file = File::create(to_extended(&temp))?;
    file.write_all(&serde_json::to_vec_pretty(report)?)?;
    sync(&file)?;
    drop(file);
    fs::rename(to_extended(&temp), to_extended(path))
}

fn journal_error(path: &Path, source: io::Error) -> RestoreError {
    RestoreError::Journal {
        path: path.to_path_buf(),
        source,
    }
}

/// `20261015-101005`, local time.
fn stamp(started_at: OffsetDateTime) -> String {
    let offset = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
    let (year, month, day) = started_at.to_offset(offset).to_calendar_date();
    let (hour, minute, second) = started_at.to_offset(offset).to_hms();
    let month = u8::from(month);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}
