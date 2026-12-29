//! `restore`: bring the findings of a backup back (SPEC-01 §4.9, SPEC-13).
//!
//! The plan of a dry run and the paths of the reports go to standard output, everything else to
//! standard error. Only what the user has named in `--steps` is touched.

mod clean;
mod content;
mod head;
mod plan_text;
mod result_text;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::future::Future;
use std::io::{self, BufRead, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context as _};
use sk_core::env::Environment;
use sk_core::logging;
use sk_core::model::FindingId;
use sk_core::CancellationToken;
use sk_engine::{PreparedRestore, RestoreJob};
use sk_restore::{
    ApplySteps, BackupSource, ConflictStrategy, OpenedBackup, PlanOptions, PlanStatus,
    RestoreError, RestoreStatus,
};
use tokio::sync::mpsc::unbounded_channel;

use crate::cli::RestoreArgs;
use crate::passphrase::{self, Purpose};
use crate::progress::{follow, Progress};
use crate::scan::ctrl_c;
use crate::{commands, say, Status};
use clean::{clean, clean_event};

/// How often a passphrase can be typed.
const TRIES: u32 = 3;

/// Restores a backup; Ctrl+C cancels it, a second one does not wait.
pub(crate) async fn run(args: RestoreArgs) -> anyhow::Result<Status> {
    let steps = content::steps_of(&args.steps);
    if steps.programs && !args.dry_run && !has_console() {
        // Before anything is changed, and also if there is nothing to install.
        bail!(
            "the step programs asks before it installs something: run it in a console window, or \
             leave it out of --steps"
        );
    }
    let path = std::path::absolute(&args.from)
        .with_context(|| format!("invalid path {}", args.from.display()))?;
    let stop = Stop::default();
    stop.on_ctrl_c();
    let Some(backup) = open(path, &stop, ask_passphrase).await? else {
        return Ok(cancelled("nothing was changed"));
    };

    // Creates nothing for a dry run, also not the data folder.
    let mut data_dir = PathBuf::new();
    if !args.dry_run {
        let data = commands::data_dir()?;
        data.create_dirs()
            .with_context(|| format!("cannot create {}", data.root.display()))?;
        data_dir = data.root;
    }
    let env = Environment::detect().context("cannot detect the environment")?;
    let logs = data_dir.join("logs");
    let _log = (!args.dry_run)
        .then(|| logging::init(&logs, &env, None))
        .transpose()
        .map_err(|error| say::err(&format!("warning: logging is off: {error}")))
        .ok();
    let session = Session {
        job: RestoreJob::new(data_dir.clone(), env),
        data_dir,
        backup,
        steps,
        strategy: args.strategy.into(),
        verify: args.verify,
        stop,
        out: &say::out,
        err: &say::err,
    };
    if args.dry_run {
        session.dry_run().await
    } else {
        session.restore(ask_for_programs).await
    }
}

/// Whether a person can read a question and answer it.
fn has_console() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

/// Ctrl+C.
#[derive(Debug, Clone, Default)]
struct Stop {
    /// The first one: end in order.
    cancel: CancellationToken,
    /// The second one: do not wait. A hung drive must not trap the user.
    force: CancellationToken,
}

impl Stop {
    fn on_ctrl_c(&self) {
        let stop = self.clone();
        tokio::spawn(async move {
            ctrl_c().await;
            stop.cancel.cancel();
            ctrl_c().await;
            stop.force.cancel();
        });
    }

    /// The result of work that only reads; `None` after Ctrl+C.
    async fn or<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            () = self.cancel.cancelled() => None,
            result = work => Some(result),
        }
    }
}

fn cancelled(state: &str) -> Status {
    say::err(&format!("cancelled; {state}"));
    Status::Cancelled
}

/// An error whose text may come from the backup.
fn failure(error: &RestoreError) -> anyhow::Error {
    anyhow!(clean(&error.to_string()))
}

async fn ask_passphrase(stop: Stop) -> anyhow::Result<Option<sk_backup::Passphrase>> {
    passphrase::read(Purpose::Existing, stop.cancel.cancelled()).await
}

/// Opens the backup, with the passphrase of `ask` if it needs one. `None` after Ctrl+C.
async fn open<F>(
    path: PathBuf,
    stop: &Stop,
    ask: impl Fn(Stop) -> F,
) -> anyhow::Result<Option<Arc<OpenedBackup>>>
where
    F: Future<Output = anyhow::Result<Option<sk_backup::Passphrase>>>,
{
    let tries = if passphrase::is_typed() { TRIES } else { 1 };
    let mut source = BackupSource {
        path,
        passphrase: None,
    };
    let mut tried = 0;
    loop {
        let progress = Progress::new();
        progress.phase("opening the backup");
        let opened = stop.or(RestoreJob::open(source.clone())).await;
        progress.finish();
        match opened {
            None => return Ok(None),
            Some(Ok(backup)) => return Ok(Some(backup)),
            Some(Err(RestoreError::PassphraseRequired)) => {}
            Some(Err(error @ RestoreError::BadPassphrase)) if tried < tries => {
                say::err(&format!("{error}; try again"));
            }
            Some(Err(error)) => return Err(failure(&error)),
        }
        tried += 1;
        match ask(stop.clone()).await? {
            Some(passphrase) => source.passphrase = Some(passphrase),
            None => return Ok(None),
        }
    }
}

/// FR-13-10: no program is installed without a consent to the agreements.
async fn ask_for_programs(count: usize, stop: Stop) -> anyhow::Result<bool> {
    say::err(&format!(
        "winget will download {count} programs and run their installers. It accepts the license \
         agreements of the programs and of the sources of winget for you."
    ));
    say::ask("Type yes to install them: ");
    let answer = tokio::task::spawn_blocking(|| {
        let mut line = String::new();
        io::stdin().lock().read_line(&mut line).map(|_| line)
    });
    let Some(answer) = stop.or(answer).await else {
        say::err("");
        return Ok(false);
    };
    let answer = answer.context("cannot read the answer")??;
    Ok(answer.trim().eq_ignore_ascii_case("yes"))
}

/// One run of the command for an open backup.
struct Session<'a> {
    job: RestoreJob,
    /// For the messages; empty in a dry run.
    data_dir: PathBuf,
    backup: Arc<OpenedBackup>,
    steps: ApplySteps,
    strategy: ConflictStrategy,
    verify: bool,
    stop: Stop,
    out: &'a dyn Fn(&str),
    err: &'a dyn Fn(&str),
}

impl Session<'_> {
    /// Shows the plan; changes nothing.
    async fn dry_run(&self) -> anyhow::Result<Status> {
        let Some(prepared) = self.plan(self.steps).await? else {
            return Ok(cancelled("nothing was changed"));
        };
        let Some(damaged) = self.damaged_by_hand().await? else {
            return Ok(cancelled("nothing was changed"));
        };
        self.print(self.out, &self.head(&damaged));
        self.print(self.out, &plan_text::plan(&prepared, self.steps));
        if self.steps.programs && self.steps != only_programs() {
            let text = "After the programs are installed, the rest is planned again: what has no \
                        place now may get one.";
            (self.out)(text);
        }
        (self.out)("This was a dry run: nothing is changed.");
        let is_whole = damaged.is_empty()
            && content::is_whole(&self.backup.manifest, self.steps)
            && plan_text::is_whole(&prepared);
        Ok(if is_whole {
            Status::Success
        } else {
            Status::Warnings
        })
    }

    /// Restores the backup. `ask` gets the number of programs to install and says whether the
    /// user wants them.
    async fn restore<F>(&self, ask: impl Fn(usize, Stop) -> F) -> anyhow::Result<Status>
    where
        F: Future<Output = anyhow::Result<bool>>,
    {
        let Some(damaged) = self.damaged_by_hand().await? else {
            return Ok(cancelled("nothing was changed"));
        };
        self.print(self.err, &self.head(&damaged));
        let rest = ApplySteps {
            programs: false,
            ..self.steps
        };
        // New programs make places for files (FR-13-18).
        let is_split = self.steps.programs && rest != ApplySteps::default();
        let passes = match is_split {
            true => vec![only_programs(), rest],
            false => vec![self.steps],
        };
        let mut state = "nothing was changed";
        // The user asked for a check, and it has found damage.
        let mut status = match damaged.is_empty() {
            true => Status::Success,
            false => Status::Warnings,
        };
        for steps in passes {
            let Some(prepared) = self.plan(steps).await? else {
                return Ok(cancelled(state));
            };
            self.print(self.err, &plan_text::plan(&prepared, steps));
            let programs = prepared.plan.programs.iter();
            let programs = programs.flat_map(|plan| &plan.packages);
            let count = programs.filter(|program| program.selected).count();
            if steps.programs && count > 0 && !ask(count, self.stop.clone()).await? {
                return Ok(cancelled(state));
            }
            match self.apply(prepared, steps).await? {
                Status::Cancelled => return Ok(Status::Cancelled),
                Status::Warnings => status = Status::Warnings,
                Status::Success => {}
            }
            state = "the step programs has ended, the others were not started";
        }
        Ok(status)
    }

    /// With `--verify`, the findings of no step that have damaged files. `None` after Ctrl+C.
    async fn damaged_by_hand(&self) -> anyhow::Result<Option<BTreeSet<FindingId>>> {
        let findings = content::by_hand(&self.backup.manifest);
        if !self.verify || findings.is_empty() {
            return Ok(Some(BTreeSet::new()));
        }
        let prepared = self.plan_of(findings).await?;
        let damaged = |prepared: PreparedRestore| {
            let findings = prepared.plan.findings.into_iter();
            let damaged = findings.filter(|f| f.status == PlanStatus::Corrupted);
            damaged.map(|finding| finding.id).collect()
        };
        Ok(prepared.map(damaged))
    }

    /// `None` after Ctrl+C.
    async fn plan(&self, steps: ApplySteps) -> anyhow::Result<Option<PreparedRestore>> {
        self.plan_of(content::selection(&self.backup.manifest, steps))
            .await
    }

    async fn plan_of(
        &self,
        selection: BTreeSet<FindingId>,
    ) -> anyhow::Result<Option<PreparedRestore>> {
        let options = PlanOptions {
            selection: Some(selection),
            default_strategy: self.strategy,
            verify_hashes: self.verify,
            cancel: self.stop.cancel.clone(),
            ..PlanOptions::default()
        };
        let progress = Progress::new();
        progress.phase("comparing the files");
        let plan = self.job.plan(Arc::clone(&self.backup), options);
        let plan = self.stop.or(plan).await;
        progress.finish();
        match plan {
            None | Some(Err(RestoreError::Cancelled)) => Ok(None),
            Some(Ok(plan)) => Ok(Some(plan)),
            Some(Err(error)) => Err(failure(&error)),
        }
    }

    async fn apply(&self, prepared: PreparedRestore, steps: ApplySteps) -> anyhow::Result<Status> {
        let prepared = Arc::new(prepared);
        let (events, received) = unbounded_channel();
        let cancel = self.stop.cancel.clone();
        let run = (self.job).apply(Arc::clone(&prepared), steps, events, cancel.clone());
        let progress = Progress::new();
        let interrupt = async {
            self.stop.cancel.cancelled().await;
            progress.print("cancelling; press Ctrl+C again to stop at once");
        };
        let on_panic = OnPanic(&self.data_dir);
        let show = |event| progress.handle(clean_event(event));
        let run = follow(run, received, cancel, interrupt, show);
        let result = tokio::select! {
            biased;
            result = run => Some(result),
            () = self.stop.force.cancelled() => None,
        };
        drop(on_panic);
        progress.finish();
        let Some(result) = result else {
            (self.err)(&format!("stopped; {}", may_remain(&self.data_dir)));
            return Ok(Status::Cancelled);
        };
        // An error means that nothing was changed.
        let report = result.map_err(|error| failure(&error))?;

        let lines = result_text::result(&report, &prepared, &self.data_dir);
        self.print(self.err, &lines);
        let path = result_text::report_path(&report, &self.data_dir);
        (self.out)(&path.display().to_string());
        match report.status {
            RestoreStatus::Finished => {
                let is_clean = result_text::is_clean(&report, self.strategy)
                    && content::is_whole(&self.backup.manifest, steps);
                Ok(if is_clean {
                    Status::Success
                } else {
                    Status::Warnings
                })
            }
            RestoreStatus::Cancelled => {
                (self.err)("cancelled; what is done stays");
                Ok(Status::Cancelled)
            }
            // Not a status of a restore that has ended, but if so, not a success.
            RestoreStatus::Interrupted | RestoreStatus::Running => {
                let reason = result_text::interrupted(&report, prepared.env());
                bail!("the restore could not go on: {}", clean(&reason));
            }
        }
    }

    fn head(&self, damaged: &BTreeSet<FindingId>) -> Vec<String> {
        head::head(
            self.backup.path(),
            &self.backup.manifest,
            self.steps,
            damaged,
        )
    }

    /// Everything that may have a text of the backup goes through here.
    fn print(&self, to: &dyn Fn(&str), lines: &[String]) {
        for line in lines {
            to(&clean(line));
        }
    }
}

fn only_programs() -> ApplySteps {
    ApplySteps {
        programs: true,
        ..ApplySteps::default()
    }
}

/// Says what is left if the restore panics.
struct OnPanic<'a>(&'a Path);

impl Drop for OnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            say::err(&format!("warning: {}", may_remain(self.0)));
        }
    }
}

fn may_remain(data_dir: &Path) -> String {
    format!(
        "the restore is not finished, a part of it may be done. Its journal is the newest file in \
         {}. A file whose name ends in .sk-tmp is an unfinished copy",
        data_dir.join("restores").display()
    )
}
