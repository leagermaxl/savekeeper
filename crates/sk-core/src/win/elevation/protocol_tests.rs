//! The whole protocol with real processes and the task `noop` (SPEC-14 §6).
//!
//! The helper is this test program, started without UAC and told to run only
//! [`helper_process`]. `pnputil` is never started: `exec` refuses it in unit tests.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::ffi::OsString;
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use time::OffsetDateTime;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use uuid::Uuid;

use super::broker::{create_pipe, Limits};
use super::helper::{pipe_name, task_file_name, TASK_DIR};
use super::here::run_here;
use super::message::{HelperMessage, MessageReader};
use super::os::{self, random, RunasError};
use super::task::{base64, TaskFile, NONCE_BYTES};
use super::*;
use crate::events::Event;
use crate::win::process::ProcessJob;
use crate::win::system::process_names;

const HELPER: &str = "protocol_tests::helper_process";
pub(super) const LONG: Duration = Duration::from_secs(20);

/// The data folder of this test program: the helper accepts no other place. Task files
/// are deleted by their broker or test, the folder and the log stay in `target`.
pub(super) fn data_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap().join("savekeeper-data");
    std::fs::create_dir_all(dir.join(TASK_DIR)).unwrap();
    std::fs::create_dir_all(dir.join("logs")).unwrap();
    dir
}

/// Arguments of the test harness that run one test with extra values.
pub(super) fn harness_args(test: &str, values: &[&str]) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![format!("win::elevation::{test}").into()];
    args.extend(["--exact", "--nocapture", "--test-threads=1"].map(OsString::from));
    args.extend(values.iter().map(OsString::from));
    args
}

/// The values given by [`harness_args`], if this process was started that way.
pub(super) fn harness_values<const N: usize>() -> Option<[String; N]> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|arg| arg == "--test-threads=1")?;
    args[at + 1..].to_vec().try_into().ok()
}

/// Not a test of its own: the helper process of the other tests.
#[test]
fn helper_process() {
    if let Some([task, pipe]) = harness_values() {
        std::process::exit(i32::from(helper::run(Path::new(&task), &pipe)));
    }
}

pub(super) fn spawn_helper(task: &Path, pipe: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(harness_args(HELPER, &[task.to_str().unwrap(), pipe]))
        .env("SK_ELEVATION_TEST", "1")
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

fn launch_direct(task: &Path, pipe: &str) -> Result<OwnedHandle, RunasError> {
    Ok(spawn_helper(task, pipe).into())
}

pub(super) fn direct_broker() -> ShellRunasBroker {
    ShellRunasBroker {
        data_dir: data_dir(),
        launch: launch_direct,
        limits: Limits::default(),
    }
}

/// The process id in `PING.EXE is running (pid N)`.
pub(super) fn child_pid(text: &str) -> Option<u32> {
    let (_, rest) = text.split_once("(pid ")?;
    rest.split_once(')')?.0.parse().ok()
}

pub(super) async fn next_child_pid(events: &mut UnboundedReceiver<Event>) -> u32 {
    loop {
        if let Some(Event::Log { message, .. }) = events.recv().await {
            if let Some(pid) = child_pid(&message) {
                return pid;
            }
        }
    }
}

pub(super) fn is_ping(pid: u32) -> bool {
    process_names()
        .get(&pid)
        .is_some_and(|name| name.eq_ignore_ascii_case("ping.exe"))
}

pub(super) fn wait_gone(pid: u32) {
    let start = Instant::now();
    while is_ping(pid) {
        assert!(start.elapsed() < LONG, "process {pid} still runs");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[tokio::test]
async fn noop_reports_progress_and_a_result() {
    let (events, mut received) = unbounded_channel();
    let outcome = direct_broker()
        .run(
            ElevatedTask::Noop { hang: false },
            events,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(outcome.stdout_tail.contains("127.0.0.1"));
    assert!(outcome.files.is_empty());
    assert!(next_child_pid(&mut received).await > 0);
}

#[tokio::test]
async fn cancel_stops_the_child_process() {
    let (events, mut received) = unbounded_channel();
    let cancel = CancellationToken::new();
    let broker = direct_broker();
    let run = broker.run(ElevatedTask::Noop { hang: true }, events, cancel.clone());
    let stop = async {
        let pid = next_child_pid(&mut received).await;
        assert!(is_ping(pid));
        cancel.cancel();
        pid
    };
    let (result, pid) = tokio::time::timeout(LONG, async { tokio::join!(run, stop) })
        .await
        .unwrap();
    assert_eq!(result, Err(ElevationError::Cancelled));
    wait_gone(pid);
}

#[tokio::test]
async fn dropping_the_call_stops_the_child_process() {
    let (events, mut received) = unbounded_channel();
    let broker = direct_broker();
    let mut run = broker.run(
        ElevatedTask::Noop { hang: true },
        events,
        CancellationToken::new(),
    );
    let pid = tokio::select! {
        result = &mut run => panic!("ended: {result:?}"),
        pid = next_child_pid(&mut received) => pid,
    };
    drop(run);
    // The runtime closes the pipe, so its thread must stay free.
    tokio::task::spawn_blocking(move || wait_gone(pid))
        .await
        .unwrap();
}

pub(super) fn new_id() -> Uuid {
    uuid::Builder::from_random_bytes(random().unwrap()).into_uuid()
}

/// Writes the task file of the process `parent`, `age` seconds old; returns it and its
/// nonce.
pub(super) fn write_task(
    dir: &Path,
    id: Uuid,
    task: &ElevatedTask,
    age: i64,
    parent: u32,
) -> (PathBuf, String) {
    let nonce = base64(&random::<NONCE_BYTES>().unwrap());
    let created = OffsetDateTime::now_utc() - time::Duration::seconds(age);
    let content = TaskFile::new(task, nonce.clone(), created, parent).unwrap();
    let file = dir.join(task_file_name(id));
    std::fs::write(&file, serde_json::to_vec(&content).unwrap()).unwrap();
    (file, nonce)
}

/// This test process as the main process, with a task file made by hand.
pub(super) struct ByHand {
    pub(super) file: PathBuf,
    nonce: String,
    pub(super) pipe: String,
    server: NamedPipeServer,
}

impl ByHand {
    pub(super) fn new(dir: &Path, task: &ElevatedTask, age: i64) -> Self {
        let id = new_id();
        let (file, nonce) = write_task(dir, id, task, age, std::process::id());
        let pipe = pipe_name(id);
        let server = create_pipe(&pipe).unwrap();
        Self {
            file,
            nonce,
            pipe,
            server,
        }
    }

    /// Runs the helper to the end; returns its messages and exit code.
    pub(super) async fn run(mut self) -> (Vec<HelperMessage>, Option<i32>) {
        let mut helper = spawn_helper(&self.file, &self.pipe);
        // A failed test leaves no process behind.
        let job = ProcessJob::new().unwrap();
        job.assign(helper.id()).unwrap();
        let messages = tokio::time::timeout(LONG, async {
            self.server.connect().await.unwrap();
            let mut reader = MessageReader::new(&mut self.server, 1 << 20);
            let mut messages = Vec::new();
            while let Ok(Some(message)) = reader.next::<HelperMessage>().await {
                let last = matches!(message, HelperMessage::Result { .. });
                messages.push(message);
                if last {
                    break;
                }
            }
            messages
        })
        .await
        .unwrap();
        drop(self.server);
        let code = helper.wait().unwrap().code();
        std::fs::remove_file(&self.file).unwrap();
        (messages, code)
    }
}

fn failed(messages: &[HelperMessage]) -> &str {
    match messages.last() {
        Some(HelperMessage::Result {
            ok: false,
            message: Some(message),
            ..
        }) => message,
        other => panic!("not a failure: {other:?}"),
    }
}

#[tokio::test]
async fn expired_task_is_refused_and_logged() {
    let data = data_dir();
    let by_hand = ByHand::new(
        &data.join(TASK_DIR),
        &ElevatedTask::Noop { hang: false },
        200,
    );
    let nonce = by_hand.nonce.clone();
    let (messages, code) = by_hand.run().await;
    assert_eq!(messages.first(), Some(&HelperMessage::Hello { nonce }));
    assert_eq!(failed(&messages), "the task is too old");
    assert_eq!(code, Some(i32::from(EXIT_REFUSED)));

    let logged = std::fs::read_dir(data.join("logs"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("elevated-"))
        .any(|entry| {
            std::fs::read_to_string(entry.path())
                .unwrap()
                .contains("refused: the task is too old")
        });
    assert!(logged);
}

#[tokio::test]
async fn real_tasks_need_administrator_rights() {
    let data = data_dir();
    let out_dir = data.join("no-such-folder");
    let task = ElevatedTask::ExportDrivers { out_dir };
    let (messages, code) = ByHand::new(&data.join(TASK_DIR), &task, 0).run().await;
    // On a computer without UAC the tests have the rights; the folder is refused then.
    if !os::is_elevated() {
        assert_eq!(failed(&messages), "the helper has no administrator rights");
    }
    assert_eq!(code, Some(i32::from(EXIT_REFUSED)));
}

#[tokio::test]
async fn task_file_outside_the_data_folder_is_not_read() {
    let data = data_dir();
    // Not in `elevation`.
    let by_hand = ByHand::new(&data, &ElevatedTask::Noop { hang: false }, 0);
    let (messages, code) = by_hand.run().await;
    assert_eq!(messages, []);
    assert_eq!(code, Some(i32::from(EXIT_REFUSED)));
}

#[test]
fn helper_without_a_pipe_or_with_a_wrong_name_is_refused() {
    let id = Uuid::from_u128(1);
    let file = data_dir().join(TASK_DIR).join(task_file_name(id));
    for pipe in [
        pipe_name(id),
        pipe_name(Uuid::from_u128(2)),
        format!(r"\\.\pipe\{}", pipe_name(id)),
        format!(r"..\{}", pipe_name(id)),
        format!("savekeeper-{}", id.simple()),
        "savekeeper-".to_owned(),
        "lsass".to_owned(),
        String::new(),
    ] {
        assert_eq!(helper::run(&file, &pipe), EXIT_REFUSED, "{pipe}");
    }
}

#[tokio::test]
async fn noop_in_this_process() {
    let (events, mut received) = unbounded_channel();
    let cancel = CancellationToken::new();
    let task = ElevatedTask::Noop { hang: false };
    let outcome = run_here(&task, &events, &cancel).await.unwrap();
    assert!(outcome.stdout_tail.contains("127.0.0.1"));
    assert!(next_child_pid(&mut received).await > 0);

    let result = AlreadyElevatedBroker.run(task, events, cancel).await;
    if os::is_elevated() {
        assert!(result.is_ok());
    } else {
        assert_eq!(result, Err(ElevationError::Unsupported));
    }
}

/// The helper through a real UAC prompt; the arguments carry what the environment
/// cannot, because UAC does not pass it on.
fn launch_uac(task: &Path, pipe: &str) -> Result<OwnedHandle, RunasError> {
    let args = harness_args(HELPER, &[task.to_str().unwrap(), pipe]);
    os::runas(&std::env::current_exe().unwrap(), &args)
}

async fn run_through_uac() -> Result<ElevatedOutcome, ElevationError> {
    let broker = ShellRunasBroker {
        launch: launch_uac,
        ..direct_broker()
    };
    let (events, _received) = unbounded_channel();
    broker
        .run(
            ElevatedTask::Noop { hang: false },
            events,
            CancellationToken::new(),
        )
        .await
}

#[tokio::test]
#[ignore = "manual: shows a UAC prompt, answer Yes"]
async fn manual_uac_accepted() {
    let outcome = run_through_uac().await.unwrap();
    assert!(outcome.stdout_tail.contains("127.0.0.1"));
}

#[tokio::test]
#[ignore = "manual: shows a UAC prompt, answer No"]
async fn manual_uac_declined() {
    assert_eq!(run_through_uac().await, Err(ElevationError::Denied));
}
