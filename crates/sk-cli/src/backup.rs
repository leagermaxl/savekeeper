//! `backup`: write findings of a saved report into a backup (SPEC-01 §4.9, SPEC-10).
//!
//! The path of the backup goes to standard output, everything else to standard error.

mod messages;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use anyhow::{bail, Context as _};
use sk_backup::{BackupError, BackupResult, BackupStatus, BackupTarget, Passphrase};
use sk_core::env::Environment;
use sk_core::events::{BackupPhase, Event, LogLevel};
use sk_core::logging;
use sk_core::model::{FindingId, IssueSeverity, ScanReport};
use sk_core::CancellationToken;
use sk_engine::BackupJob;
use tokio::sync::mpsc::unbounded_channel;

use crate::cli::BackupArgs;
use crate::passphrase::Purpose;
use crate::progress::{follow, Progress};
use crate::scan::ctrl_c;
use crate::{commands, passphrase, Status};

/// Makes a backup; Ctrl+C cancels it.
pub(crate) async fn run(args: BackupArgs) -> anyhow::Result<Status> {
    let report = Arc::new(read_report(&args.report)?);
    let selection = select(&report, &args.select)?;
    let target = BackupTarget {
        parent_dir: std::path::absolute(&args.to)
            .with_context(|| format!("invalid target folder {}", args.to.display()))?,
        // `sk-backup` chooses it (FR-10-14).
        name: String::new(),
    };

    let data = commands::data_dir()?;
    if let Err(error) = data.create_dirs() {
        eprintln!("warning: cannot create {}: {error}", data.root.display());
    }
    let env = Environment::detect().context("cannot detect the environment")?;
    let _log = logging::init(&data.logs(), &env, None)
        .map_err(|error| eprintln!("warning: logging is off: {error}"))
        .ok();
    let config = commands::load_config(&data);
    let encrypt = args.encrypt || config.backup.encrypt;
    let data_dir = data.root.clone();
    let mut job = BackupJob::new(Arc::new(config), data.root.clone(), env)
        .with_app_version(env!("CARGO_PKG_VERSION").to_owned());
    if let Some(format) = args.format {
        job = job.with_format(format.into());
    }

    // One for the prompt and the backup: Ctrl+C between them is not lost.
    let interrupt = ctrl_c();
    tokio::pin!(interrupt);
    if encrypt {
        // Nobody should type a passphrase for a backup that cannot start.
        job = job.with_passphrase(Passphrase::from(String::new()));
    }
    check(&job, &report, &selection, &target)?;
    if encrypt {
        eprintln!("{}", messages::PLAIN_COPY_WARNING);
        match passphrase::read(Purpose::New, &mut interrupt).await? {
            Some(passphrase) => job = job.with_passphrase(passphrase),
            None => {
                eprintln!("cancelled");
                return Ok(Status::Cancelled);
            }
        }
    }
    // A hung network drive must not trap the user.
    let force = async {
        ctrl_c().await;
        ctrl_c().await;
    };
    execute(&job, report, selection, target, &data_dir, interrupt, force).await
}

/// Loads the report of `scan --out`.
fn read_report(path: &Path) -> anyhow::Result<ScanReport> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read the report {}", path.display()))?;
    // Windows PowerShell adds a byte order mark to redirected output.
    ScanReport::from_json(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("{} is not a scan report", path.display()))
}

/// The findings of `--select`: `default`, `all` or a file with their ids.
fn select(report: &ScanReport, select: &Path) -> anyhow::Result<BTreeSet<FindingId>> {
    let findings = report.findings.iter();
    let selection: BTreeSet<FindingId> = if select == Path::new("default") {
        findings
            .filter(|f| f.default_selected)
            .map(|f| f.id.clone())
            .collect()
    } else if select == Path::new("all") {
        findings.map(|f| f.id.clone()).collect()
    } else {
        let text = std::fs::read_to_string(select)
            .with_context(|| format!("cannot read the list of ids {}", select.display()))?;
        select_ids(report, &text)?
    };
    if selection.is_empty() {
        bail!("no findings of the report are selected, there is nothing to back up");
    }
    Ok(selection)
}

/// One id per line; empty lines and lines with `#` are ignored.
fn select_ids(report: &ScanReport, text: &str) -> anyhow::Result<BTreeSet<FindingId>> {
    let mut selection = BTreeSet::new();
    let mut unknown = Vec::new();
    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    for line in lines.filter(|line| !line.is_empty() && !line.starts_with('#')) {
        match report.findings.iter().find(|f| f.id.as_str() == line) {
            Some(finding) => {
                selection.insert(finding.id.clone());
            }
            None => unknown.push(line),
        }
    }
    if !unknown.is_empty() {
        // A backup without them would look complete.
        bail!("the report has no findings {}", messages::list(&unknown));
    }
    Ok(selection)
}

/// Prints what the user should know before the backup; an error if it cannot start.
fn check(
    job: &BackupJob,
    report: &Arc<ScanReport>,
    selection: &BTreeSet<FindingId>,
    target: &BackupTarget,
) -> anyhow::Result<()> {
    let request = job.request(Arc::clone(report), selection.clone(), target.clone());
    let estimate = job
        .estimate(&request)
        .map_err(|error| messages::failure(&error, report, target))?;
    for warning in &estimate.warnings {
        eprintln!("warning: {}", messages::warning(warning, report));
    }
    if !estimate.blockers.is_empty() {
        bail!(messages::blocked(&estimate.blockers, report, target));
    }
    eprintln!("{}", messages::plan(&estimate, selection.len(), target));
    Ok(())
}

/// Runs `job`, shows its events and result, and cancels it when `interrupt` completes. When
/// `force` does, it does not wait for the end of the backup any more.
async fn execute(
    job: &BackupJob,
    report: Arc<ScanReport>,
    selection: BTreeSet<FindingId>,
    target: BackupTarget,
    data_dir: &Path,
    interrupt: impl Future<Output = ()>,
    force: impl Future<Output = ()>,
) -> anyhow::Result<Status> {
    let (events, received) = unbounded_channel();
    let cancel = CancellationToken::new();
    let progress = Progress::new();
    let warned = Cell::new(false);
    let finishing = Cell::new(false);
    let run = job.run(
        Arc::clone(&report),
        selection,
        target.clone(),
        events,
        cancel.clone(),
    );
    let interrupt = async {
        interrupt.await;
        progress.print(messages::interrupted(finishing.get()));
    };
    let on_panic = OnPanic {
        target: &target.parent_dir,
        data_dir,
    };
    let run = follow(run, received, cancel, interrupt, |event| {
        warned.set(warned.get() || is_warning(&event));
        let finish = BackupPhase::Finish;
        if matches!(event, Event::BackupPhaseStarted { phase } if phase == finish) {
            finishing.set(true);
        }
        progress.handle(event);
    });
    let result = tokio::select! {
        biased;
        result = run => Some(result),
        () = force => None,
    };
    drop(on_panic);
    progress.finish();
    let Some(result) = result else {
        // Without looking into the folder: the drive may not answer.
        eprintln!(
            "stopped; {}",
            messages::may_remain(&target.parent_dir, data_dir)
        );
        return Ok(Status::Cancelled);
    };
    match result {
        Ok(result) => finished(&result, warned.get()),
        Err(error) if error.is_cancelled() => {
            eprintln!("cancelled");
            for line in messages::left_behind(&error) {
                eprintln!("warning: {line}");
            }
            Ok(Status::Cancelled)
        }
        Err(error) => Err(failed(&error, &report, &target)),
    }
}

/// Says what is left on the disk if the backup panics.
struct OnPanic<'a> {
    target: &'a Path,
    data_dir: &'a Path,
}

impl Drop for OnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            for stale in sk_backup::stale_partials(self.target) {
                eprintln!("warning: {}", messages::unfinished(&stale.path));
            }
            let text = messages::may_remain(self.target, self.data_dir);
            eprintln!("warning: {text}");
        }
    }
}

/// Prints what is not saved and what is left on the disk; returns the error itself.
fn failed(error: &BackupError, report: &ScanReport, target: &BackupTarget) -> anyhow::Error {
    for line in messages::not_saved_after(error) {
        eprintln!("{line}");
    }
    for line in messages::left_behind(error) {
        eprintln!("warning: {line}");
    }
    messages::failure(error, report, target)
}

fn is_warning(event: &Event) -> bool {
    match event {
        Event::Issue { issue } => issue.severity != IssueSeverity::Info,
        Event::Log { level, .. } => matches!(level, LogLevel::Warn | LogLevel::Error),
        _ => false,
    }
}

/// Shows the result of a backup that is written.
fn finished(result: &BackupResult, warned: bool) -> anyhow::Result<Status> {
    for line in messages::summary(result) {
        eprintln!("{line}");
    }
    if let Some(path) = &result.unencrypted_copy {
        eprintln!("warning: {}", messages::unencrypted_copy(path));
    }
    if result.status == BackupStatus::VerifyFailed {
        bail!(
            "the backup is damaged: the check after writing found differences. Do not rely on \
             {}; make a new backup, better on another drive",
            result.output_path.display()
        );
    }
    println!("{}", result.output_path.display());
    let clean = result.status == BackupStatus::Complete && result.unencrypted_copy.is_none();
    Ok(if clean && !warned {
        Status::Success
    } else {
        Status::Warnings
    })
}
