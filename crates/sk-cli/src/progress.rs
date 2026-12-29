//! Scan progress on standard error with `indicatif` (SPEC-01 §4.5).

use std::fmt::Write as _;
use std::future::Future;
use std::time::Duration;

use indicatif::{HumanBytes, ProgressBar, ProgressStyle};
use sk_core::events::{BackupPhase, Event, InstallStage, LogLevel, RestorePhase, ScanPhase};
use sk_core::model::{IssueSeverity, ScanIssue};
use sk_core::CancellationToken;
use tokio::sync::mpsc::UnboundedReceiver;

/// A spinner with the current phase; issues and log lines go above it.
/// Hidden when standard error is not a terminal, except the printed lines.
pub(crate) struct Progress {
    bar: ProgressBar,
}

impl Progress {
    pub(crate) fn new() -> Self {
        let bar = ProgressBar::new_spinner();
        if let Ok(style) = ProgressStyle::with_template("{spinner} {prefix:.bold} {wide_msg}") {
            bar.set_style(style);
        }
        bar.enable_steady_tick(Duration::from_millis(100));
        Self { bar }
    }

    /// Shows one pipeline event.
    pub(crate) fn handle(&self, event: Event) {
        match event {
            Event::PhaseStarted { phase } => {
                self.bar.set_prefix(phase_name(phase));
                self.bar.set_message("");
            }
            Event::Progress {
                done,
                total,
                current,
                ..
            } => self.bar.set_message(progress_message(done, total, current)),
            Event::Issue { issue } => self.print(&issue_line(&issue)),
            Event::Log { level, message } => {
                self.print(&format!("{}: {message}", level_name(level)))
            }
            Event::BackupProgress {
                bytes_done,
                bytes_total,
                files_done,
                files_total,
                current,
            } => {
                let bytes = format!("{} of {}", HumanBytes(bytes_done), HumanBytes(bytes_total));
                let files = progress_message(files_done, Some(files_total), current);
                self.bar.set_message(format!("{bytes}, {files}"));
            }
            Event::BackupPhaseStarted { phase } => {
                self.bar.set_prefix(backup_phase_name(phase));
                self.bar.set_message("");
            }
            Event::RestorePhaseStarted { phase } => self.phase(restore_phase_name(phase)),
            Event::ProgramInstall { id, stage } => {
                self.bar.set_message(format!("{id}: {}", stage_name(stage)));
            }
            Event::PhaseFinished { .. } | Event::FindingsAdded { .. } => {}
        }
    }

    /// Shows what is done now.
    pub(crate) fn phase(&self, name: &'static str) {
        self.bar.set_prefix(name);
        self.bar.set_message("");
    }

    /// Prints a line above the spinner, also when the spinner is hidden.
    pub(crate) fn print(&self, line: &str) {
        self.bar.suspend(|| crate::say::err(line));
    }

    pub(crate) fn finish(&self) {
        self.bar.finish_and_clear();
    }
}

/// Waits for `run`, passes its events to `show` and cancels it when `interrupt` completes.
pub(crate) async fn follow<T>(
    run: impl Future<Output = T>,
    mut events: UnboundedReceiver<Event>,
    cancel: CancellationToken,
    interrupt: impl Future<Output = ()>,
    mut show: impl FnMut(Event),
) -> T {
    tokio::pin!(run, interrupt);
    let mut interrupted = false;
    let result = loop {
        tokio::select! {
            biased;
            () = &mut interrupt, if !interrupted => {
                interrupted = true;
                cancel.cancel();
            }
            result = &mut run => break result,
            Some(event) = events.recv() => show(event),
        }
    };
    while let Ok(event) = events.try_recv() {
        show(event);
    }
    result
}

fn phase_name(phase: ScanPhase) -> &'static str {
    match phase {
        ScanPhase::Environment => "environment",
        ScanPhase::Collect => "collect",
        ScanPhase::Heuristics => "heuristics",
        ScanPhase::Measure => "measure",
        ScanPhase::Classify => "classify",
        ScanPhase::Score => "score",
        ScanPhase::Done => "done",
    }
}

fn backup_phase_name(phase: BackupPhase) -> &'static str {
    match phase {
        BackupPhase::Exports => "exports",
        BackupPhase::Registry => "registry",
        BackupPhase::Files => "files",
        BackupPhase::Verify => "verify",
        BackupPhase::Encrypt => "encrypt",
        BackupPhase::CheckEncrypted => "check encrypted",
        BackupPhase::Finish => "finish",
    }
}

fn restore_phase_name(phase: RestorePhase) -> &'static str {
    match phase {
        RestorePhase::Programs => "programs",
        RestorePhase::Files => "files",
        RestorePhase::Registry => "registry",
        RestorePhase::Wifi => "wifi",
        RestorePhase::Drivers => "drivers",
    }
}

fn stage_name(stage: InstallStage) -> &'static str {
    match stage {
        InstallStage::Started => "started",
        InstallStage::Found => "found",
        InstallStage::Downloading => "downloading",
        InstallStage::Installing => "installing",
        InstallStage::Installed => "installed",
        InstallStage::AlreadyInstalled => "already installed",
        InstallStage::Failed => "failed",
    }
}

fn level_name(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Debug => "debug",
        LogLevel::Info => "info",
        LogLevel::Warn => "warning",
        LogLevel::Error => "error",
    }
}

fn progress_message(done: u64, total: Option<u64>, current: Option<String>) -> String {
    let mut text = match total {
        Some(total) => format!("{done}/{total}"),
        None => done.to_string(),
    };
    if let Some(current) = current {
        let _ = write!(text, " {current}");
    }
    text
}

/// `warning [games] collector.failed error=boom path={HOME}\x`.
pub(crate) fn issue_line(issue: &ScanIssue) -> String {
    let severity = match issue.severity {
        IssueSeverity::Info => "info",
        IssueSeverity::Warning => "warning",
        IssueSeverity::Error => "error",
    };
    let mut line = format!("{severity} [{}] {}", issue.source, issue.message_key);
    for (key, value) in &issue.message_args {
        let _ = write!(line, " {key}={value}");
    }
    if let Some(path) = &issue.path {
        let _ = write!(line, " path={path}");
    }
    line
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn issue_is_one_line() {
        let issue = ScanIssue {
            severity: IssueSeverity::Error,
            source: "games".to_owned(),
            path: Some(r"{HOME}\x".to_owned()),
            message_key: "collector.failed".to_owned(),
            message_args: BTreeMap::from([("error".to_owned(), "boom".to_owned())]),
        };
        assert_eq!(
            issue_line(&issue),
            r"error [games] collector.failed error=boom path={HOME}\x"
        );
    }

    #[test]
    fn backup_phase_is_shown_with_its_progress() {
        let progress = Progress::new();
        progress.handle(Event::BackupPhaseStarted {
            phase: BackupPhase::CheckEncrypted,
        });
        assert_eq!(progress.bar.prefix(), "check encrypted");
        progress.handle(Event::BackupProgress {
            bytes_done: 1024,
            bytes_total: 2048,
            files_done: 0,
            files_total: 1,
            current: Some("b.zip.age".to_owned()),
        });
        assert_eq!(progress.bar.prefix(), "check encrypted");
        let message = progress.bar.message();
        assert_eq!(message, "1.00 KiB of 2.00 KiB, 0/1 b.zip.age");
        // What the previous phase did is not shown under the name of the next one.
        progress.handle(Event::BackupPhaseStarted {
            phase: BackupPhase::Finish,
        });
        assert_eq!(progress.bar.prefix(), "finish");
        assert_eq!(progress.bar.message(), "");
    }

    #[test]
    fn restore_phase_is_shown_with_its_programs() {
        let progress = Progress::new();
        progress.handle(Event::RestorePhaseStarted {
            phase: RestorePhase::Programs,
        });
        progress.handle(Event::ProgramInstall {
            id: "Git.Git".to_owned(),
            stage: InstallStage::Downloading,
        });
        assert_eq!(progress.bar.prefix(), "programs");
        assert_eq!(progress.bar.message(), "Git.Git: downloading");
        progress.handle(Event::RestorePhaseStarted {
            phase: RestorePhase::Files,
        });
        assert_eq!(progress.bar.prefix(), "files");
        assert_eq!(progress.bar.message(), "");
    }

    #[test]
    fn progress_text() {
        assert_eq!(progress_message(3, Some(10), None), "3/10");
        assert_eq!(progress_message(3, None, Some("a".to_owned())), "3 a");
    }
}
