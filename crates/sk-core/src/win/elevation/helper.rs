//! The elevated side: `--elevated-helper` (SPEC-14 §4.5.1).
//!
//! The helper lives only as long as its caller listens: when the pipe closes or the
//! caller ends, the child process is killed and the helper exits. Every wait has a limit;
//! calls without one are left to the [watchdog](super::watchdog).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use time::OffsetDateTime;
use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::mpsc;
use tokio::time::timeout;
use uuid::Uuid;
use windows::Win32::Foundation::ERROR_INVALID_PARAMETER;

use super::exec::{self, execute, TaskError};
use super::guard::{self, describe, Prepared};
use super::log::Log;
use super::message::{
    send, HelperMessage, MessageReader, ParentMessage, MAX_HELPER_MESSAGE, MAX_PARENT_MESSAGE,
};
use super::os::{self, Caller};
use super::staging::Note;
use super::task::{Refusal, TaskFile, MAX_BYTES};
use super::watchdog::{Cleanup, Watchdog, RESERVE, SETUP_LIMIT};
use super::{ElevatedOutcome, ElevatedTask, EXIT_CANCELLED, EXIT_FAILED, EXIT_OK, EXIT_REFUSED};
use crate::path::eq_ci;
use crate::CancellationToken;

/// Prefix of the pipe name; the rest is the id of the task file.
pub(super) const PIPE_PREFIX: &str = "savekeeper-";

/// Subfolder of the data folder with the task files.
pub(super) const TASK_DIR: &str = "elevation";

/// How often the helper looks whether the caller is alive.
const ALIVE_INTERVAL: Duration = Duration::from_secs(1);

/// How long the helper waits for the caller to read the result and close the pipe.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(10);

/// Line of the log; a helper that hangs after it waits for the task file.
pub(super) const CALLER_CHECKED: &str = "the caller is checked";

/// Longest wait for the last lines of the log.
const LOG_LIMIT: Duration = Duration::from_secs(1);

/// Runs the helper; returns its exit code.
pub(super) fn run(task_file: &Path, pipe: &str) -> u8 {
    // This thread only talks: whatever opens files of the user runs in other threads,
    // which may never come back.
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return EXIT_FAILED;
    };
    let (code, watchdog) = runtime.block_on(serve(task_file, pipe));
    // Does not wait for stuck threads.
    runtime.shutdown_background();
    if let Some(watchdog) = watchdog {
        watchdog.finish();
    }
    code
}

async fn serve(task_file: &Path, pipe: &str) -> (u8, Option<Watchdog>) {
    // Without a caller there is nobody to report to, and no user whose data folder may
    // be written: only the exit code tells about these refusals.
    let (client, caller) = match connect(task_file, pipe) {
        Ok(connected) => connected,
        Err(refusal) => return (refusal_code(&refusal), None),
    };
    let exe = Caller::current().and_then(|own| own.image()).ok();
    let helper = Helper {
        log: Log::start(Arc::clone(&caller), exe.clone()),
        caller,
        exe,
        stop: CancellationToken::new(),
        cleanup: Cleanup::default(),
    };
    let watchdog = Watchdog::start(
        Arc::clone(&helper.caller),
        helper.stop.clone(),
        helper.cleanup.clone(),
        helper.log.clone(),
        SETUP_LIMIT,
        || os::end_process(EXIT_CANCELLED),
    );
    let Ok(watchdog) = watchdog else {
        return (EXIT_FAILED, None);
    };
    let code = helper.talk(client, task_file.to_owned(), &watchdog).await;
    helper.log.line(&format!("exit code {code}"));
    helper.log.flush(LOG_LIMIT);
    (code, Some(watchdog))
}

/// What the parts of the helper share.
#[derive(Clone)]
struct Helper {
    caller: Arc<Caller>,
    exe: Option<PathBuf>,
    log: Log,
    stop: CancellationToken,
    cleanup: Cleanup,
}

impl Helper {
    /// The whole conversation; returns the exit code.
    async fn talk(&self, client: NamedPipeClient, task_file: PathBuf, watchdog: &Watchdog) -> u8 {
        let (reader, mut writer) = tokio::io::split(client);
        let watcher = tokio::spawn(watch(reader, Arc::clone(&self.caller), self.stop.clone()));

        let this = self.clone();
        let read = self.blocking(move || {
            check_caller(&this.caller, this.exe.as_deref())?;
            this.log.line(CALLER_CHECKED);
            let data_dirs = this.data_dirs();
            read_task(&this.caller, &task_file, &data_dirs).map(|file| (file, data_dirs))
        });
        let (file, data_dirs) = match read.await {
            Some(Ok(read)) => read,
            // The pipe closes without a word: the caller has not proved who it is, or the
            // nonce that begins the conversation is not known.
            Some(Err(refusal)) => return self.refused(&refusal),
            None => return EXIT_CANCELLED,
        };
        let hello = HelperMessage::Hello {
            nonce: file.nonce.clone(),
        };
        if send(&mut writer, &hello).await.is_err() {
            return EXIT_CANCELLED;
        }

        let this = self.clone();
        let checked = self.blocking(move || this.check_task(&file, &data_dirs));
        let result = match checked.await {
            Some(Ok((prepared, limit))) => {
                if !watchdog.extend(limit + RESERVE) {
                    // The watchdog could end this process in the middle of the task.
                    self.log
                        .line("the preparation took too long, the task is not started");
                    return EXIT_CANCELLED;
                }
                // The preparation may have ended before the end of the caller was noticed.
                if self.stop.is_cancelled() || !self.caller.is_alive() {
                    self.log.line("stopped, the task is not started");
                    Err(TaskError::Cancelled)
                } else {
                    self.run_task(prepared, &mut writer).await
                }
            }
            Some(Err(refusal)) => Err(TaskError::Refused(refusal)),
            None => Err(TaskError::Cancelled),
        };
        let (message, code) = match result {
            Ok(outcome) => finished(outcome),
            Err(TaskError::Refused(refusal)) => {
                (failure(refusal.to_string()), self.refused(&refusal))
            }
            Err(TaskError::Cancelled) => (failure("cancelled".to_owned()), EXIT_CANCELLED),
            Err(TaskError::Failed(text)) => (failure(text), EXIT_FAILED),
        };
        if send(&mut writer, &message).await.is_ok() {
            // The end of this process would throw away what the caller has not read yet.
            let _ = timeout(CLOSE_TIMEOUT, watcher).await;
        }
        code
    }

    /// Runs `work` in another thread; `None` if the helper is stopped before it ends. The
    /// thread is then left alone: it may be stuck.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let work = tokio::task::spawn_blocking(work);
        tokio::select! {
            biased;
            result = work => result.ok(),
            () = self.stop.cancelled() => None,
        }
    }

    fn data_dirs(&self) -> Vec<PathBuf> {
        self.exe
            .as_deref()
            .map(|exe| guard::data_dirs(&self.caller, exe))
            .unwrap_or_default()
    }

    fn refused(&self, refusal: &Refusal) -> u8 {
        let code = refusal_code(refusal);
        if code == EXIT_REFUSED {
            self.log.line(&format!("refused: {refusal}"));
        } else {
            self.log.line(&refusal.to_string());
        }
        code
    }

    /// Returns the checked task and the longest time it may take.
    fn check_task(
        &self,
        file: &TaskFile,
        data_dirs: &[PathBuf],
    ) -> Result<(Prepared, Duration), Refusal> {
        let task = file.check(OffsetDateTime::now_utc(), self.caller.pid())?;
        let name = match &task {
            ElevatedTask::ExportDrivers { .. } => "export_drivers",
            ElevatedTask::RestoreDrivers { .. } => "restore_drivers",
            #[cfg(test)]
            ElevatedTask::Noop { .. } | ElevatedTask::FakeExport { .. } => "test",
        };
        self.log.line(&format!("task {name}"));
        if !os::is_elevated() && !allowed_without_rights(&task) {
            return Err(Refusal::NotElevated);
        }
        let prepared = guard::prepare(&task, &self.caller, data_dirs)?;
        Ok((prepared, exec::timeout(&task)))
    }

    /// Runs the task and passes its progress on. A caller that does not take messages
    /// stops the task.
    async fn run_task(
        &self,
        prepared: Prepared,
        writer: &mut WriteHalf<NamedPipeClient>,
    ) -> Result<ElevatedOutcome, TaskError> {
        let (notes, mut received) = mpsc::unbounded_channel();
        let result = {
            let work = execute(prepared, &self.caller, &self.stop, &self.cleanup, notes);
            tokio::pin!(work);
            loop {
                tokio::select! {
                    result = &mut work => break result,
                    Some(note) = received.recv() => {
                        if self.pass_on(note, writer).await.is_err() {
                            self.stop.cancel();
                        }
                    }
                }
            }
        };
        while let Ok(note) = received.try_recv() {
            // A closed pipe is noticed when the result is sent.
            let _ = self.pass_on(note, writer).await;
        }
        result
    }

    async fn pass_on(
        &self,
        note: Note,
        writer: &mut WriteHalf<NamedPipeClient>,
    ) -> std::io::Result<()> {
        match note {
            Note::Progress(message) => send(writer, &HelperMessage::Progress { message }).await,
            Note::Log(text) => {
                self.log.line(&text);
                Ok(())
            }
        }
    }
}

/// Connects to the pipe and opens the process that serves it. The name must belong to
/// the task file, `savekeeper-<uuid>` and `<uuid>.json`.
///
/// The pipe server cannot act with the rights of the helper: the default of
/// `ClientOptions` lets it only identify the client (`SECURITY_IDENTIFICATION`).
fn connect(task_file: &Path, pipe: &str) -> Result<(NamedPipeClient, Arc<Caller>), Refusal> {
    let id = pipe
        .strip_prefix(PIPE_PREFIX)
        .and_then(|id| Uuid::try_parse(id).ok())
        .ok_or(Refusal::PipeName)?;
    if pipe != pipe_name(id) || task_file.file_name() != Some(task_file_name(id).as_ref()) {
        return Err(Refusal::PipeName);
    }
    let client = ClientOptions::new()
        .open(pipe_path(pipe))
        .map_err(|_| Refusal::NoPipe)?;
    let pid = os::pipe_server(&client).map_err(|e| Refusal::Caller(describe(&e)))?;
    Ok((client, Arc::new(open_caller(pid)?)))
}

pub(super) fn open_caller(pid: u32) -> Result<Caller, Refusal> {
    Caller::open(pid).map_err(|e| {
        // `OpenProcess`: no process has this id. 0 is not an id but an unknown server.
        if pid != 0 && e.raw_os_error() == Some(ERROR_INVALID_PARAMETER.0 as i32) {
            Refusal::CallerEnded
        } else {
            Refusal::Caller(describe(&e))
        }
    })
}

/// The exit code: 3 only if something is wrong with the task or the caller. A caller that
/// has ended has cancelled its task. Without a pipe it is not known whether there was a
/// caller at all, so [`Refusal::NoPipe`] stays a refusal.
pub(super) fn refusal_code(refusal: &Refusal) -> u8 {
    match refusal {
        Refusal::CallerEnded => EXIT_CANCELLED,
        _ => EXIT_REFUSED,
    }
}

/// The caller must be alive and run the same exe (SPEC-14 §4.5.2).
pub(super) fn check_caller(caller: &Caller, own_exe: Option<&Path>) -> Result<(), Refusal> {
    if !caller.is_alive() {
        return Err(Refusal::CallerEnded);
    }
    let image = caller.image().map_err(|e| {
        // It may have ended since the check above.
        if caller.is_alive() {
            Refusal::Caller(describe(&e))
        } else {
            Refusal::CallerEnded
        }
    })?;
    if own_exe.is_some_and(|own| eq_ci(own, &image)) {
        Ok(())
    } else {
        Err(Refusal::ForeignCaller)
    }
}

/// Reads the task file once, through one handle. It must lie directly in `elevation` of
/// a data folder.
fn read_task(caller: &Caller, path: &Path, data_dirs: &[PathBuf]) -> Result<TaskFile, Refusal> {
    let known = path.parent().is_some_and(|parent| {
        data_dirs
            .iter()
            .any(|dir| eq_ci(&dir.join(TASK_DIR), parent))
    });
    if !known {
        return Err(Refusal::TaskFileLocation);
    }
    let file = guard::open_exact_file(caller, path)?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Refusal::TaskFile(describe(&e)))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Refusal::TaskFile("too large".to_owned()));
    }
    TaskFile::parse(&bytes)
}

/// Protocol tests start the helper without UAC (SPEC-14 §6).
#[cfg(test)]
fn allowed_without_rights(task: &ElevatedTask) -> bool {
    matches!(
        task,
        ElevatedTask::Noop { .. } | ElevatedTask::FakeExport { .. }
    ) && std::env::var_os("SK_ELEVATION_TEST").is_some_and(|value| value == "1")
}

#[cfg(not(test))]
fn allowed_without_rights(_task: &ElevatedTask) -> bool {
    false
}

/// Stops the task when the caller asks for it, writes anything else, closes the pipe or
/// ends. Returns when the pipe is closed.
async fn watch(reader: ReadHalf<NamedPipeClient>, caller: Arc<Caller>, stop: CancellationToken) {
    let mut reader = MessageReader::new(reader, MAX_PARENT_MESSAGE);
    let mut alive = tokio::time::interval(ALIVE_INTERVAL);
    loop {
        tokio::select! {
            message = reader.next::<ParentMessage>() => {
                stop.cancel();
                if !matches!(message, Ok(Some(ParentMessage::Cancel))) {
                    return;
                }
            }
            _ = alive.tick() => {
                if !caller.is_alive() {
                    stop.cancel();
                    return;
                }
            }
        }
    }
}

/// The message and the exit code of a finished task.
fn finished(outcome: ElevatedOutcome) -> (HelperMessage, u8) {
    let mut files = Vec::with_capacity(outcome.files.len());
    let mut size = 0;
    for file in outcome.files {
        let Ok(file) = file.into_os_string().into_string() else {
            return (
                failure("a file name is not Unicode".to_owned()),
                EXIT_FAILED,
            );
        };
        // In JSON every backslash takes two bytes.
        size += 2 * file.len() + 3;
        files.push(file);
    }
    if size > MAX_HELPER_MESSAGE / 2 {
        return (failure("too many files".to_owned()), EXIT_FAILED);
    }
    let message = HelperMessage::Result {
        ok: true,
        exit_code: Some(outcome.exit_code),
        files,
        stdout_tail: outcome.stdout_tail,
        message: None,
    };
    (message, EXIT_OK)
}

fn failure(text: String) -> HelperMessage {
    HelperMessage::Result {
        ok: false,
        exit_code: None,
        files: Vec::new(),
        stdout_tail: String::new(),
        message: Some(text),
    }
}

/// Name of the pipe of a task, for `--pipe`.
pub(super) fn pipe_name(id: Uuid) -> String {
    format!("{PIPE_PREFIX}{id}")
}

/// Full name of a pipe for the Windows API.
pub(super) fn pipe_path(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

pub(super) fn task_file_name(id: Uuid) -> String {
    format!("{id}.json")
}
