//! The backup that is being restored (SPEC-13 §4.7): what is open, its last plan and its
//! programs. The jobs are [`crate::jobs::restore_open`] and [`crate::jobs::restore_programs`].

pub mod dto;
pub mod errors;
pub mod options;
pub mod plan_dto;
pub mod planning;
pub mod programs;
pub mod tools;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use sk_core::events::InstallStage;
use sk_core::CancellationToken;
use sk_engine::PreparedRestore;
use sk_restore::OpenedBackup;

use crate::error::CmdError;
use crate::jobs::JobId;
use dto::{InstallingDto, OpenedBackupDto, OpeningDto, ProgramStageDto, RestoreStateDto};
use options::RestoreOptionsDto;
use programs::ProgramsInstalledDto;

/// The open backup. Its lock is never held together with another one of the state.
#[derive(Clone, Default)]
pub struct Restore(Arc<Mutex<Inner>>);

#[derive(Default)]
struct Inner {
    opening: Option<OpeningDto>,
    session: Option<Session>,
}

struct Session {
    backup: Arc<OpenedBackup>,
    dto: OpenedBackupDto,
    /// Stops the running plan. A plan that is ready is taken only if this was not cancelled.
    planning: CancellationToken,
    /// Options of the last plan that was made.
    options: Option<RestoreOptionsDto>,
    planned: Option<Arc<Planned>>,
    /// `planned` is not what the user sees, or programs were installed since.
    outdated: bool,
    installing: Option<InstallingDto>,
    installed: Option<ProgramsInstalledDto>,
    /// Stays, however the installations end.
    install_started: bool,
}

/// What the last `restore_plan` has made.
pub struct Planned {
    /// Of the findings the user wants: this is what gets restored.
    pub selected: Arc<PreparedRestore>,
    /// Of all findings, for the rows and the conflicts of the others.
    pub all: Arc<PreparedRestore>,
}

/// The right to put a plan into the state.
pub struct PlanTicket {
    /// The backup to plan.
    pub backup: Arc<OpenedBackup>,
    /// Cancelled when nobody wants the plan any more.
    pub cancel: CancellationToken,
}

impl Restore {
    /// The job `job` begins to open the backup at `path`. The one that is open is closed.
    /// It counts as being opened until the result is dropped, also by a panic.
    pub fn opening(&self, job: JobId, path: String) -> Opening {
        let old = {
            let mut inner = self.lock();
            inner.opening = Some(OpeningDto { job, path });
            inner.session.take()
        };
        // It may be large: not under the lock.
        close(old);
        Opening {
            restore: self.clone(),
            job,
        }
    }

    /// The job has opened `backup`. `false` if the page does not want it any more.
    pub fn opened(&self, job: JobId, backup: Arc<OpenedBackup>, dto: OpenedBackupDto) -> bool {
        let mut inner = self.lock();
        if inner
            .opening
            .take_if(|opening| opening.job == job)
            .is_none()
        {
            return false;
        }
        inner.session = Some(Session {
            backup,
            dto,
            planning: CancellationToken::new(),
            options: None,
            planned: None,
            outdated: false,
            installing: None,
            installed: None,
            install_started: false,
        });
        true
    }

    /// Closes the backup and stops its plan. The program may write to its drive again.
    pub fn close(&self) {
        let old = {
            let mut inner = self.lock();
            inner.opening = None;
            inner.session.take()
        };
        close(old);
    }

    /// Starts a new plan and stops the running one. The last one counts no longer, even if this
    /// one fails: it has other options than the page.
    pub fn begin_plan(&self) -> Result<PlanTicket, CmdError> {
        let mut inner = self.lock();
        let session = inner.session.as_mut().ok_or_else(not_open)?;
        if session.installing.is_some() {
            return Err(CmdError::new("busy"));
        }
        session.supersede();
        Ok(PlanTicket {
            backup: Arc::clone(&session.backup),
            cancel: session.planning.clone(),
        })
    }

    /// Keeps the plan of `ticket`, or answers `cancelled` if nobody wants it any more.
    pub fn end_plan(
        &self,
        ticket: &PlanTicket,
        planned: Arc<Planned>,
        options: RestoreOptionsDto,
    ) -> Result<(), CmdError> {
        let mut inner = self.lock();
        // Under the lock: whoever cancels it holds the lock too.
        let session = (inner.session.as_mut()).filter(|_| !ticket.cancel.is_cancelled());
        let session = session.ok_or_else(|| CmdError::new("cancelled"))?;
        session.options = Some(options);
        session.outdated = false;
        let old = session.planned.replace(planned);
        drop(inner);
        drop(old);
        Ok(())
    }

    /// The last plan, also if it is outdated: what the page shows. `plan_outdated` if there is
    /// none.
    pub fn shown_plan(&self) -> Result<Arc<Planned>, CmdError> {
        let inner = self.lock();
        let session = inner.session.as_ref().ok_or_else(not_open)?;
        session.planned.clone().ok_or_else(plan_outdated)
    }

    /// The last plan if it may be carried out: it has the options of the page, and no programs
    /// were installed since. Else `plan_outdated`.
    pub fn current_plan(&self) -> Result<Arc<Planned>, CmdError> {
        let inner = self.lock();
        let session = inner.session.as_ref().ok_or_else(not_open)?;
        let planned = session.planned.clone().filter(|_| !session.outdated);
        planned.ok_or_else(plan_outdated)
    }

    /// The job installs `programs` of `backup`; the plan is outdated from now on. `None` if the
    /// backup is not open any more.
    pub fn begin_install(
        &self,
        job: JobId,
        backup: &Arc<OpenedBackup>,
        programs: &[String],
    ) -> Option<Installing> {
        let mut inner = self.lock();
        let session = inner.session.as_mut();
        let session = session.filter(|session| Arc::ptr_eq(&session.backup, backup))?;
        session.supersede();
        session.installed = None;
        session.install_started = true;
        session.installing = Some(InstallingDto {
            job,
            programs: programs
                .iter()
                .map(|id| ProgramStageDto {
                    id: id.clone(),
                    stage: None,
                })
                .collect(),
        });
        Some(Installing {
            restore: self.clone(),
            job,
        })
    }

    /// Where the restore is; `None` if no backup is open or being opened.
    pub fn state(&self) -> Option<RestoreStateDto> {
        let inner = self.lock();
        let session = inner.session.as_ref();
        if inner.opening.is_none() && session.is_none() {
            return None;
        }
        Some(RestoreStateDto {
            opening: inner.opening.clone(),
            backup: session.map(|session| session.dto.clone()),
            options: session.and_then(|session| session.options.clone()),
            installing: session.and_then(|session| session.installing.clone()),
            installed: session.and_then(|session| session.installed.clone()),
            install_started: session.is_some_and(|session| session.install_started),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // Every change is complete before anything that could panic.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Session {
    fn supersede(&mut self) {
        self.planning.cancel();
        self.planning = CancellationToken::new();
        self.outdated = true;
    }
}

/// A backup is being opened until this is dropped.
pub struct Opening {
    restore: Restore,
    job: JobId,
}

impl Drop for Opening {
    fn drop(&mut self) {
        let mut inner = self.restore.lock();
        inner.opening.take_if(|opening| opening.job == self.job);
    }
}

/// An installation is running until this is dropped, also by a panic.
pub struct Installing {
    restore: Restore,
    job: JobId,
}

impl Installing {
    /// A program got to another stage.
    pub fn stage(&self, id: &str, stage: InstallStage) {
        self.change(|session| {
            let programs = session
                .installing
                .iter_mut()
                .flat_map(|it| &mut it.programs);
            for program in programs.filter(|program| program.id == id) {
                program.stage = Some(stage);
            }
        });
    }

    /// It is over.
    pub fn end(self, result: ProgramsInstalledDto) {
        self.change(|session| session.installed = Some(result));
    }

    fn change(&self, change: impl FnOnce(&mut Session)) {
        let mut inner = self.restore.lock();
        let is_own = |session: &&mut Session| {
            let installing = session.installing.as_ref();
            installing.is_some_and(|installing| installing.job == self.job)
        };
        if let Some(session) = inner.session.as_mut().filter(is_own) {
            change(session);
        }
    }
}

impl Drop for Installing {
    fn drop(&mut self) {
        self.change(|session| session.installing = None);
    }
}

fn close(session: Option<Session>) {
    if let Some(session) = session {
        session.planning.cancel();
    }
}

fn not_open() -> CmdError {
    CmdError::new("restore_not_open")
}

fn plan_outdated() -> CmdError {
    CmdError::new("plan_outdated")
}
