//! The unprivileged side (SPEC-14 §4.5.1): task file, pipe, UAC prompt, answers.

use std::ffi::OsString;
use std::io::{self, Write};
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use time::OffsetDateTime;
use tokio::io::{ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::exec;
use super::helper::{pipe_name, pipe_path, task_file_name, TASK_DIR};
use super::message::{send, HelperMessage, MessageReader, ParentMessage, MAX_HELPER_MESSAGE};
use super::os::{self, Caller, RunasError, Security};
use super::task::{base64, Refusal, TaskFile, NONCE_BYTES};
use super::{
    guard, paths, ElevatedOutcome, ElevatedTask, ElevationBroker, ElevationError, ShellRunasBroker,
    EXIT_CANCELLED, EXIT_FAILED, EXIT_REFUSED,
};
use crate::events::{Event, EventSink, LogLevel};
use crate::path::eq_ci;
use crate::CancellationToken;

/// Starts the helper for a task file and a pipe name; blocks until UAC is answered.
pub(super) type LaunchFn = fn(&Path, &str) -> Result<OwnedHandle, RunasError>;

/// Longest progress text passed on to the events.
const MAX_PROGRESS_CHARS: usize = 300;

/// How often the state of the helper process is asked.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Limits of every wait, so that a silent helper cannot hang the backup.
#[derive(Debug, Clone, Copy)]
pub(super) struct Limits {
    /// The UAC prompt; Windows itself closes it after two minutes.
    pub(super) launch: Duration,
    /// From the start of the helper to its connection.
    pub(super) connect: Duration,
    /// Between two messages; the helper sends progress every 2 s.
    pub(super) idle: Duration,
    /// Added to the time the task itself may take.
    pub(super) reserve: Duration,
    /// For the helper to stop after a cancellation, and to exit after its result.
    pub(super) stop: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            launch: Duration::from_secs(300),
            connect: Duration::from_secs(30),
            idle: Duration::from_secs(60),
            reserve: Duration::from_secs(120),
            stop: Duration::from_secs(10),
        }
    }
}

/// Starts this exe with `--elevated-helper` through UAC.
pub(super) fn launch_runas(task_file: &Path, pipe: &str) -> Result<OwnedHandle, RunasError> {
    let exe = std::env::current_exe().map_err(RunasError::Failed)?;
    os::runas(&exe, &helper_args(task_file, pipe))
}

pub(super) fn helper_args(task_file: &Path, pipe: &str) -> [OsString; 4] {
    [
        super::HELPER_OPTION.into(),
        task_file.into(),
        "--pipe".into(),
        pipe.into(),
    ]
}

#[async_trait]
impl ElevationBroker for ShellRunasBroker {
    async fn run(
        &self,
        task: ElevatedTask,
        events: EventSink,
        cancel: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError> {
        if cancel.is_cancelled() {
            return Err(ElevationError::Cancelled);
        }
        let id = os::random()
            .map(|bytes| uuid::Builder::from_random_bytes(bytes).into_uuid())
            .map_err(|e| protocol("random numbers", &e))?;
        let pipe = pipe_name(id);
        let server = create_pipe(&pipe).map_err(|e| protocol("pipe", &e))?;
        // Another thread, because the calls may not come back (see `watchdog`).
        let file = {
            let (broker, task) = (self.clone(), task.clone());
            let create = tokio::task::spawn_blocking(move || {
                let data_dir = broker.check(&task)?;
                PendingTask::create(&data_dir, id, &task)
            });
            limited(create, self.limits.connect, &cancel).await?
        };

        let helper = self.start(&file.path, &pipe, &cancel).await?;
        let mut session = Session {
            helper,
            limits: self.limits,
            cancel,
        };
        let work = session.run(server, &file.nonce, &task, &events);
        timeout(exec::timeout(&task) + self.limits.reserve, work)
            .await
            .unwrap_or(Err(ElevationError::Timeout))
    }
}

impl ShellRunasBroker {
    /// Everything the helper would refuse anyway, before the user sees a UAC prompt.
    /// Returns the real path of the data folder: the helper accepts no links.
    fn check(&self, task: &ElevatedTask) -> Result<PathBuf, ElevationError> {
        let caller = Caller::current().map_err(|e| protocol("own process", &e))?;
        if os::needs_other_account(&caller) {
            return Err(ElevationError::Unsupported);
        }
        let exe = caller.image().map_err(|e| protocol("own exe", &e))?;
        let data_dirs = guard::data_dirs(&caller, &exe);
        let data_dir =
            guard::real_dir(&caller, &self.data_dir).map_err(|e| protocol("data folder", &e))?;
        let plain = data_dir.to_str().is_some_and(paths::is_plain_absolute);
        if !plain || !data_dirs.iter().any(|dir| eq_ci(dir, &data_dir)) {
            return Err(refused(&Refusal::TaskFileLocation));
        }
        guard::prepare(task, &caller, &data_dirs)
            .map(|_| data_dir)
            .map_err(|refusal| refused(&refusal))
    }

    /// Shows the UAC prompt in a thread of its own: the call blocks and needs COM.
    async fn start(
        &self,
        task_file: &Path,
        pipe: &str,
        cancel: &CancellationToken,
    ) -> Result<OwnedHandle, ElevationError> {
        let (sender, receiver) = oneshot::channel();
        let (launch, task_file, pipe) = (self.launch, task_file.to_owned(), pipe.to_owned());
        std::thread::Builder::new()
            .name("sk-elevation".to_owned())
            .spawn(move || {
                // After a cancellation nobody receives the handle. A helper started later
                // finds neither the pipe nor the task file and exits.
                let _ = sender.send(launch(&task_file, &pipe));
            })
            .map_err(|e| protocol("thread", &e))?;
        let started = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(ElevationError::Cancelled),
            started = timeout(self.limits.launch, receiver) => started,
        };
        match started {
            Err(_) => Err(ElevationError::Timeout),
            Ok(Err(_)) => Err(ElevationError::Protocol("the launch failed".to_owned())),
            Ok(Ok(Err(RunasError::Denied))) => Err(ElevationError::Denied),
            Ok(Ok(Err(RunasError::Failed(e)))) => {
                tracing::warn!(error = %e, "cannot start the elevated helper");
                Err(ElevationError::Unsupported)
            }
            Ok(Ok(Ok(helper))) => Ok(helper),
        }
    }
}

/// The result of a thread that may be stuck.
pub(super) async fn limited<T>(
    work: JoinHandle<Result<T, ElevationError>>,
    limit: Duration,
    cancel: &CancellationToken,
) -> Result<T, ElevationError> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(ElevationError::Cancelled),
        done = timeout(limit, work) => match done {
            Err(_) => Err(ElevationError::Timeout),
            Ok(Err(_)) => Err(ElevationError::Protocol("a check crashed".to_owned())),
            Ok(Ok(result)) => result,
        },
    }
}

/// The only instance of the pipe, for this user and administrators of this computer.
/// Fails if somebody has already created a pipe with the name.
pub(super) fn create_pipe(name: &str) -> io::Result<NamedPipeServer> {
    let security = Security::private(true)?;
    let mut attributes = security.attributes();
    let mut options = ServerOptions::new();
    options
        .first_pipe_instance(true)
        .max_instances(1)
        .reject_remote_clients(true);
    // SAFETY: `attributes` is a SECURITY_ATTRIBUTES whose descriptor lives in `security`;
    // both outlive the call.
    unsafe {
        options.create_with_security_attributes_raw(
            pipe_path(name),
            std::ptr::from_mut(&mut attributes).cast(),
        )
    }
}

/// The task file; deleted when dropped.
struct PendingTask {
    path: PathBuf,
    nonce: String,
}

impl PendingTask {
    fn create(data_dir: &Path, id: Uuid, task: &ElevatedTask) -> Result<Self, ElevationError> {
        let nonce = base64(&os::random::<NONCE_BYTES>().map_err(|e| protocol("nonce", &e))?);
        let content = TaskFile::new(
            task,
            nonce.clone(),
            OffsetDateTime::now_utc(),
            std::process::id(),
        )
        .map_err(|refusal| refused(&refusal))?;
        let write = || {
            let dir = data_dir.join(TASK_DIR);
            std::fs::create_dir_all(&dir)?;
            // For the log of the helper.
            std::fs::create_dir_all(data_dir.join("logs"))?;
            let path = dir.join(task_file_name(id));
            let mut file = os::create_private_file(&path)?;
            // From here on `Drop` deletes the file.
            let pending = Self { path, nonce };
            file.write_all(&serde_json::to_vec_pretty(&content)?)?;
            Ok(pending)
        };
        write().map_err(|e: io::Error| protocol("task file", &e))
    }
}

impl Drop for PendingTask {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            tracing::warn!(error = %e, "cannot delete the task file of the elevated helper");
        }
    }
}

/// The conversation with a started helper. Dropping the pipe stops the helper.
struct Session {
    helper: OwnedHandle,
    limits: Limits,
    cancel: CancellationToken,
}

type Reader = MessageReader<ReadHalf<NamedPipeServer>>;

impl Session {
    async fn run(
        &mut self,
        server: NamedPipeServer,
        nonce: &str,
        task: &ElevatedTask,
        events: &EventSink,
    ) -> Result<ElevatedOutcome, ElevationError> {
        let connected = tokio::select! {
            biased;
            () = self.cancel.cancelled() => return Err(ElevationError::Cancelled),
            connected = timeout(self.limits.connect, server.connect()) => connected,
            code = self.exited() => return Err(ended(Some(code))),
        };
        connected
            .map_err(|_| ElevationError::Timeout)?
            .map_err(|e| protocol("connection", &e))?;
        let helper = os::process_id(&self.helper);
        let client = os::pipe_client(&server).map_err(|e| protocol("connection", &e))?;
        if helper == 0 || client != helper {
            return Err(ElevationError::Protocol(
                "another process has connected to the pipe".to_owned(),
            ));
        }

        let (reader, mut writer) = tokio::io::split(server);
        let mut reader = MessageReader::new(reader, MAX_HELPER_MESSAGE);
        let mut greeted = false;
        loop {
            let message = tokio::select! {
                biased;
                () = self.cancel.cancelled() => {
                    return Err(self.stop(reader, &mut writer).await);
                }
                message = timeout(self.limits.idle, reader.next()) => message,
            };
            let message = message
                .map_err(|_| ElevationError::Timeout)?
                .map_err(|e| protocol("message", &e))?;
            match message {
                Some(HelperMessage::Hello { nonce: received }) if !greeted => {
                    if received != nonce {
                        return Err(ElevationError::Protocol("wrong nonce".to_owned()));
                    }
                    greeted = true;
                }
                Some(HelperMessage::Progress { message }) if greeted => {
                    report(events, LogLevel::Info, &message);
                }
                Some(HelperMessage::Result {
                    ok,
                    exit_code,
                    files,
                    stdout_tail,
                    message,
                }) if greeted => {
                    // The helper exits when the pipe is closed.
                    drop((reader, writer));
                    let code = timeout(self.limits.stop, self.exited()).await.ok();
                    if !ok && code == Some(i32::from(EXIT_CANCELLED)) {
                        return Err(ElevationError::Cancelled);
                    }
                    if !ok {
                        return Err(ElevationError::HelperFailed {
                            code: code.unwrap_or(i32::from(EXIT_FAILED)),
                            message: message.unwrap_or_default(),
                        });
                    }
                    let Some(exit_code) = exit_code else {
                        return Err(ElevationError::Protocol("no exit code".to_owned()));
                    };
                    return Ok(ElevatedOutcome {
                        exit_code,
                        stdout_tail,
                        files: check_files(task, files)?,
                    });
                }
                Some(_) => {
                    return Err(ElevationError::Protocol("unexpected message".to_owned()));
                }
                None => {
                    let code = timeout(self.limits.stop, self.exited()).await.ok();
                    return Err(ended(code));
                }
            }
        }
    }

    /// Asks the helper to stop and gives it some time, so that `pnputil` does not write
    /// any more when the caller cleans up. The closed pipe stops it in any case.
    async fn stop(
        &self,
        mut reader: Reader,
        writer: &mut WriteHalf<NamedPipeServer>,
    ) -> ElevationError {
        if send(writer, &ParentMessage::Cancel).await.is_ok() {
            let drain = async {
                while let Ok(Some(message)) = reader.next::<HelperMessage>().await {
                    if matches!(message, HelperMessage::Result { .. }) {
                        break;
                    }
                }
            };
            let _ = timeout(self.limits.stop, drain).await;
        }
        ElevationError::Cancelled
    }

    /// Waits for the end of the helper process and returns its exit code.
    async fn exited(&self) -> i32 {
        loop {
            match os::exit_code(&self.helper) {
                Ok(Some(code)) => return code,
                Ok(None) => sleep(POLL_INTERVAL).await,
                Err(_) => return i32::from(EXIT_FAILED),
            }
        }
    }
}

/// The helper has gone without a result.
fn ended(code: Option<i32>) -> ElevationError {
    match code {
        // Nobody has cancelled here: the watchdog has ended a stuck helper.
        Some(code) if code == i32::from(EXIT_CANCELLED) => ElevationError::Timeout,
        Some(code) if code == i32::from(EXIT_REFUSED) => ElevationError::HelperFailed {
            code,
            message: "the helper refused the task, see its log".to_owned(),
        },
        Some(code) => ElevationError::HelperFailed {
            code,
            message: "the helper ended without a result".to_owned(),
        },
        None => ElevationError::Protocol("the helper closed the pipe".to_owned()),
    }
}

/// The files must be where the task was to write them.
pub(super) fn check_files(
    task: &ElevatedTask,
    files: Vec<String>,
) -> Result<Vec<PathBuf>, ElevationError> {
    let dir = match task {
        ElevatedTask::ExportDrivers { out_dir } => out_dir.to_str(),
        _ => None,
    };
    let ok = |file: &String| {
        paths::is_plain_absolute(file) && dir.is_some_and(|dir| paths::is_inside(file, dir))
    };
    if !files.iter().all(ok) {
        return Err(ElevationError::Protocol(
            "a file outside the target folder".to_owned(),
        ));
    }
    Ok(files.into_iter().map(PathBuf::from).collect())
}

pub(super) fn report(events: &EventSink, level: LogLevel, text: &str) {
    let text: String = text.chars().take(MAX_PROGRESS_CHARS).collect();
    // Nobody listening is not an error.
    let _ = events.send(Event::Log {
        level,
        message: format!("elevated task: {text}"),
    });
}

pub(super) fn protocol(what: &str, error: &io::Error) -> ElevationError {
    ElevationError::Protocol(format!("{what}: {error}"))
}

pub(super) fn refused(refusal: &Refusal) -> ElevationError {
    ElevationError::HelperFailed {
        code: i32::from(EXIT_REFUSED),
        message: refusal.to_string(),
    }
}
