//! Single tasks with administrator rights (SPEC-14 §4.5).
//!
//! The main process stays unprivileged. For one [`ElevatedTask`] it starts its own exe
//! again through UAC with `--elevated-helper <task.json> --pipe <name>`; the helper
//! ([`helper_main`]) runs the task and reports over a named pipe.
//!
//! The helper has administrator rights and its input comes from an unprivileged process,
//! so nothing in the task file is trusted:
//! - the task is one of a closed list, without command lines or program paths;
//! - the caller is the process that serves the pipe; it must be alive and run the same exe;
//! - the data folders are computed from the exe and the caller's profile, not read from
//!   the task;
//! - files are opened with the rights of the caller (impersonation), so the helper never
//!   opens what the caller could not, and a path that goes through a link is refused;
//! - `pnputil` never writes with administrator rights where the caller can write: it
//!   exports to a folder of administrators, the files are copied as the caller;
//! - the checked folder stays open while the task runs, so it and its parents cannot be
//!   renamed or replaced with a junction.
//!
//! Outside Windows everything is a stub: [`ElevationError::Unsupported`].

use std::path::PathBuf;
use std::process::ExitCode;

use async_trait::async_trait;

use crate::events::EventSink;
use crate::CancellationToken;

#[cfg(windows)]
mod broker;
#[cfg(windows)]
mod exec;
#[cfg(windows)]
mod guard;
#[cfg(windows)]
mod helper;
#[cfg(windows)]
mod here;
#[cfg(windows)]
mod log;
#[cfg_attr(not(windows), allow(dead_code))]
mod message;
mod mock;
#[cfg(windows)]
mod os;
#[cfg_attr(not(windows), allow(dead_code))]
mod paths;
mod request;
#[cfg(windows)]
mod staging;
#[cfg_attr(not(windows), allow(dead_code))]
mod task;
#[cfg(windows)]
mod watchdog;

#[cfg(all(test, windows))]
mod broker_tests;
#[cfg(all(test, windows))]
mod caller_tests;
#[cfg(all(test, windows))]
mod guard_tests;
#[cfg(all(test, windows))]
mod protocol_tests;
#[cfg(all(test, windows))]
mod staging_tests;
#[cfg(all(test, windows))]
mod test_os;
#[cfg(all(test, windows))]
mod watchdog_tests;

pub use mock::MockBroker;
pub use request::{HelperRequest, HELPER_OPTION};

/// Exit code of the helper: the task is done.
#[cfg_attr(not(windows), allow(dead_code))]
const EXIT_OK: u8 = 0;
/// Exit code of the helper: the task was started and failed.
#[cfg_attr(not(windows), allow(dead_code))]
const EXIT_FAILED: u8 = 1;
/// Exit code of the helper: the task was cancelled or the caller is gone.
#[cfg_attr(not(windows), allow(dead_code))]
const EXIT_CANCELLED: u8 = 2;
/// Exit code of the helper, and `code` of [`ElevationError::HelperFailed`], when the task
/// was refused by the checks of SPEC-14 §4.5.2-4.5.3.
pub const EXIT_REFUSED: u8 = 3;

/// A task the helper can run: the closed list of SPEC-14 §4.5.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevatedTask {
    /// `pnputil /export-driver *` into `out_dir` (SPEC-06 `drivers`), through a folder
    /// only administrators can open.
    ExportDrivers {
        /// Existing empty folder inside the `.partial` folder of a backup or the data folder.
        out_dir: PathBuf,
    },
    /// `pnputil /add-driver "<dir>\*.inf" /subdirs /install` (SPEC-13 FR-13-12).
    RestoreDrivers {
        /// Folder with `*.inf` files: `<backup>\system\drivers`, or inside the data folder.
        dir: PathBuf,
    },
    /// Protocol tests only (SPEC-14 §6): starts a harmless process instead of `pnputil`.
    #[cfg(test)]
    Noop {
        /// Run until cancelled instead of ending at once.
        hang: bool,
    },
    /// Stuck copy tests only: the export with `cmd.exe` instead of `pnputil`; the copy
    /// opens `stuck` before every file.
    #[cfg(test)]
    FakeExport {
        /// As in `ExportDrivers`.
        out_dir: PathBuf,
        /// The staging folder.
        staging: PathBuf,
        /// A file that the test keeps from being opened.
        stuck: PathBuf,
    },
}

/// Runs an [`ElevatedTask`] with administrator rights.
#[async_trait]
pub trait ElevationBroker: Send + Sync {
    /// Runs the task to the end. Progress goes to `events` as `Event::Log`.
    ///
    /// Must be called inside a Tokio runtime with I/O and time enabled. A cancelled task
    /// is [`ElevationError::Cancelled`].
    async fn run(
        &self,
        task: ElevatedTask,
        events: EventSink,
        cancel: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError>;
}

/// Why an elevated task did not succeed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ElevationError {
    /// The user declined the UAC prompt.
    #[error("administrator rights were declined")]
    Denied,
    /// The task was cancelled.
    #[error("the elevated task was cancelled")]
    Cancelled,
    /// The task failed or was refused.
    #[error("elevated task failed (code {code}): {message}")]
    HelperFailed {
        /// Exit code of the helper: 1 failed, [`EXIT_REFUSED`].
        code: i32,
        /// Reason, in English, for the log.
        message: String,
    },
    /// The UAC prompt, the helper or its answers took too long.
    #[error("the elevated helper timed out")]
    Timeout,
    /// The helper could not be reached or did not follow the protocol.
    #[error("elevated helper protocol error: {0}")]
    Protocol(String),
    /// This user or system cannot run elevated tasks.
    #[error("administrator rights are not available")]
    Unsupported,
}

/// Result of a finished elevated task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElevatedOutcome {
    /// Exit code of `pnputil`. Not always 0: an export with some files is a success
    /// (SPEC-06 `drivers_export_exit_code`), 3010 after a restore asks for a restart.
    pub exit_code: i32,
    /// End of the output of `pnputil` (localized text).
    pub stdout_tail: String,
    /// Files written by the task, absolute and sorted.
    pub files: Vec<PathBuf>,
}

/// Runs tasks in a helper process started through UAC (SPEC-14 §4.5.1).
#[derive(Debug, Clone)]
pub struct ShellRunasBroker {
    #[cfg_attr(not(windows), allow(dead_code))]
    data_dir: PathBuf,
    #[cfg(windows)]
    launch: broker::LaunchFn,
    #[cfg(windows)]
    limits: broker::Limits,
}

impl ShellRunasBroker {
    /// A broker for the data folder `savekeeper-data` of this program
    /// ([`DataDir::root`](crate::config::DataDir)); the helper refuses any other folder.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
            #[cfg(windows)]
            launch: broker::launch_runas,
            #[cfg(windows)]
            limits: broker::Limits::default(),
        }
    }
}

/// Runs tasks in this process, which already has administrator rights; the checks and
/// the code are those of the helper. [`ElevationError::Unsupported`] without the rights.
#[derive(Debug, Clone, Copy, Default)]
pub struct AlreadyElevatedBroker;

#[cfg(not(windows))]
#[async_trait]
impl ElevationBroker for ShellRunasBroker {
    async fn run(
        &self,
        _task: ElevatedTask,
        _events: EventSink,
        _cancel: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError> {
        Err(ElevationError::Unsupported)
    }
}

#[cfg(not(windows))]
#[async_trait]
impl ElevationBroker for AlreadyElevatedBroker {
    async fn run(
        &self,
        _task: ElevatedTask,
        _events: EventSink,
        _cancel: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError> {
        Err(ElevationError::Unsupported)
    }
}

/// Entry point of `--elevated-helper <task.json> --pipe <name>` for both programs
/// (SPEC-14 §4.4). `pipe` is the name without `\\.\pipe\`.
///
/// Prints nothing. Exit codes: 0 done, 1 failed, 2 cancelled or the caller is gone,
/// 3 refused (always outside Windows).
#[cfg(windows)]
pub fn helper_main(task_file: PathBuf, pipe: String) -> ExitCode {
    ExitCode::from(helper::run(&task_file, &pipe))
}

/// Entry point of the helper (stub: refuses every task outside Windows).
#[cfg(not(windows))]
pub fn helper_main(_task_file: PathBuf, _pipe: String) -> ExitCode {
    ExitCode::from(EXIT_REFUSED)
}

#[cfg(all(test, not(windows)))]
mod stub_tests {
    use super::*;

    #[tokio::test]
    async fn brokers_are_unsupported() {
        let brokers: [&dyn ElevationBroker; 2] =
            [&ShellRunasBroker::new("data"), &AlreadyElevatedBroker];
        for broker in brokers {
            let (events, _rx) = tokio::sync::mpsc::unbounded_channel();
            let result = broker
                .run(
                    ElevatedTask::Noop { hang: false },
                    events,
                    CancellationToken::new(),
                )
                .await;
            assert_eq!(result, Err(ElevationError::Unsupported));
        }
    }
}
