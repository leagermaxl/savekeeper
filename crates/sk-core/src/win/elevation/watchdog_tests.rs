//! The helper ends when its caller is gone, even while a file call never returns
//! (SPEC-14 §4.5.3). The stuck calls are real: see [`Oplock`].

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::unbounded_channel;

use super::broker::create_pipe;
use super::guard_tests::{junction, Temp};
use super::helper::{pipe_path, CALLER_CHECKED, TASK_DIR};
use super::here::run_here;
use super::log::{file_name, open, Log};
use super::message::HelperMessage;
use super::os::{exit_code, process_id, Caller, RunasError};
use super::protocol_tests::*;
use super::test_os::Oplock;
use super::watchdog::{Cleanup, Watchdog, GRACE, SETUP_LIMIT};
use super::*;
use crate::win::process::ProcessJob;

const CANCELLED: Option<i32> = Some(EXIT_CANCELLED as i32);

/// Starts the helper for the main process below; shows the task file and the helper. In
/// the mode `pause` it waits in between for a line of the test.
fn launch(task: &Path, pipe: &str) -> Result<OwnedHandle, RunasError> {
    let [_, mode, _] = harness_values().unwrap();
    println!("\n(task {})", task.display());
    if mode == "pause" {
        wait_for_line();
    }
    let helper: OwnedHandle = spawn_helper(task, pipe).into();
    println!("\n(helper {})", process_id(&helper));
    Ok(helper)
}

fn wait_for_line() {
    std::io::stdin().read_line(&mut String::new()).unwrap();
}

/// The task of the mode `copy`, in the folder `base`.
pub(super) fn stuck_export(base: &Path) -> ElevatedTask {
    ElevatedTask::FakeExport {
        out_dir: base.join(r"S.partial\drivers"),
        staging: base.join("staging"),
        stuck: base.join("stuck"),
    }
}

/// Not a test of its own: the main process of the other tests, which they kill.
#[tokio::test]
async fn broker_process() {
    let Some([name, mode, base]) = harness_values() else {
        return;
    };
    if name != "broker" {
        return;
    }
    wait_for_line();
    if mode == "serve" {
        // Only a pipe for a helper the test starts.
        let server = create_pipe(&base).unwrap();
        println!("\n(pipe {})", server.as_raw_handle() as usize);
        wait_for_line();
        return;
    }
    let task = match mode.as_str() {
        "copy" => stuck_export(Path::new(&base)),
        _ => ElevatedTask::Noop { hang: true },
    };
    let (events, mut received) = unbounded_channel();
    let broker = ShellRunasBroker {
        launch,
        ..direct_broker()
    };
    let run = broker.run(task, events, CancellationToken::new());
    let print = async {
        println!("\n(ping {})", next_child_pid(&mut received).await);
    };
    let _ = tokio::join!(run, print);
}

/// The main process and everything it starts; all are killed when this is dropped.
pub(super) struct Main {
    pub(super) child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    _job: ProcessJob,
}

impl Main {
    pub(super) fn start(exe: &Path, mode: &str, base: &Path) -> Self {
        let values = ["broker", mode, base.to_str().unwrap()];
        let job = ProcessJob::new().unwrap();
        let mut child = Command::new(exe)
            .args(harness_args("watchdog_tests::broker_process", &values))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        if let Err(e) = job.assign(child.id()) {
            let _ = child.kill();
            panic!("{e}");
        }
        let (sender, lines) = channel();
        let stdout = child.stdout.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = sender.send(line);
            }
        });
        let mut main = Self {
            stdin: child.stdin.take().unwrap(),
            child,
            lines,
            _job: job,
        };
        // It starts nothing before this line, so its children are in the job too.
        main.go_on();
        main
    }

    fn go_on(&mut self) {
        self.stdin.write_all(b"\n").unwrap();
    }

    /// The value of the next line `(<name> <value>)`.
    pub(super) fn value(&self, name: &str) -> String {
        let prefix = format!("({name} ");
        loop {
            let line = self.lines.recv_timeout(LONG).unwrap();
            if let Some(value) = line.strip_prefix(&prefix) {
                return value.strip_suffix(')').unwrap().to_owned();
            }
        }
    }

    fn helper(&self) -> OwnedHandle {
        let pid = self.value("helper").parse().unwrap();
        Caller::open(pid).unwrap().into_process()
    }

    pub(super) fn kill(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

fn wait_exit(process: &OwnedHandle) -> Option<i32> {
    let start = Instant::now();
    while start.elapsed() < LONG {
        if let Some(code) = exit_code(process).unwrap() {
            return Some(code);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// What the helpers have logged since the test began: process ids come back, and the log
/// of the data folder stays from run to run.
pub(super) struct HelperLog {
    name: String,
    skip: usize,
}

impl HelperLog {
    pub(super) fn new() -> Self {
        let name = file_name();
        let skip = Self::read(&name).len();
        Self { name, skip }
    }

    fn read(name: &str) -> String {
        fs::read_to_string(data_dir().join("logs").join(name)).unwrap_or_default()
    }

    /// The lines of one helper.
    pub(super) fn of(&self, helper: &OwnedHandle) -> String {
        let mut text = Self::read(&self.name).split_off(self.skip);
        // Midnight.
        if file_name() != self.name {
            text += &Self::read(&file_name());
        }
        let id = format!(" [{}] ", process_id(helper));
        text.lines()
            .filter(|line| line.contains(&id))
            .map(|line| format!("{line}\n"))
            .collect()
    }

    /// Waits until the helper has accepted its caller. After that only the task file can
    /// be opened by it: an oplock alone does not tell who has broken it.
    pub(super) fn wait_checked(&self, helper: &OwnedHandle) {
        let start = Instant::now();
        while !self.of(helper).contains(CALLER_CHECKED) {
            assert!(start.elapsed() < LONG, "log: {:?}", self.of(helper));
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits for the exit code 2. On another one shows what the helper has logged;
    /// nothing at all: it was refused before it had a caller.
    pub(super) fn assert_cancelled(&self, helper: &OwnedHandle) {
        let code = wait_exit(helper);
        assert_eq!(code, CANCELLED, "log of the helper: {:?}", self.of(helper));
    }
}

pub(super) fn own_exe() -> PathBuf {
    std::env::current_exe().unwrap()
}

#[test]
fn helper_stops_when_the_main_process_dies() {
    let log = HelperLog::new();
    let mut main = Main::start(&own_exe(), "noop", Path::new("-"));
    let task = main.value("task");
    let helper = main.helper();
    let ping = main.value("ping").parse().unwrap();
    assert!(is_ping(ping));
    main.kill();
    log.assert_cancelled(&helper);
    wait_gone(ping);
    fs::remove_file(task).unwrap();
}

/// The reviewed case: somebody holds an oplock on the log. The program is a copy, because
/// the data folder is next to it and the log of the other tests must stay usable.
#[test]
fn stuck_log_does_not_keep_the_helper() {
    let temp = Temp::new();
    let exe = temp.path.join("helper.exe");
    fs::copy(own_exe(), &exe).unwrap();
    let logs = temp.dir(r"savekeeper-data\logs");
    let oplock = Oplock::take(&logs.join(file_name())).unwrap();

    let mut main = Main::start(&exe, "noop", Path::new("-"));
    let helper = main.helper();
    assert!(oplock.is_waited_for(LONG), "the log was not opened");
    // The task runs without its log.
    let ping = main.value("ping").parse().unwrap();
    assert!(is_ping(ping));
    main.kill();
    assert_eq!(wait_exit(&helper), CANCELLED);
    wait_gone(ping);
}

#[test]
fn stuck_task_file_does_not_keep_the_helper() {
    let log = HelperLog::new();
    let mut main = Main::start(&own_exe(), "pause", Path::new("-"));
    let task = PathBuf::from(main.value("task"));
    let oplock = Oplock::take(&task).unwrap();
    main.go_on();
    let helper = main.helper();
    log.wait_checked(&helper);
    assert!(oplock.is_waited_for(LONG), "the task file was not opened");
    assert_eq!(exit_code(&helper).unwrap(), None);
    main.kill();
    log.assert_cancelled(&helper);
    drop(oplock);
    fs::remove_file(task).unwrap();
}

/// The caller lives and keeps the pipe open: only the deadline is left.
#[tokio::test]
async fn stuck_setup_ends_at_the_deadline() {
    let task = ElevatedTask::Noop { hang: false };
    let by_hand = ByHand::new(&data_dir().join(TASK_DIR), &task, 0);
    let oplock = Oplock::take(&by_hand.file).unwrap();
    let job = ProcessJob::new().unwrap();
    let log = HelperLog::new();
    let start = Instant::now();
    let helper = spawn_helper(&by_hand.file, &by_hand.pipe);
    job.assign(helper.id()).unwrap();
    log.assert_cancelled(&helper.into());
    assert!(start.elapsed() >= SETUP_LIMIT + GRACE);
    drop(oplock);
    fs::remove_file(&by_hand.file).unwrap();
}

/// The preparation ends after its deadline, but before the watchdog ends the process.
#[tokio::test]
async fn late_task_is_not_started() {
    // By itself, not by the watchdog. It has two seconds, which a busy computer can take.
    for _ in 0..5 {
        let (greeted, took) = end_of_a_late_task().await;
        if greeted && took < GRACE / 2 {
            return;
        }
    }
    panic!("it does not end by itself");
}

/// Whether the helper came to its greeting, and the time from the end of the late
/// preparation to its end. The greeting is missing if the watchdog was faster.
async fn end_of_a_late_task() -> (bool, Duration) {
    let task = ElevatedTask::Noop { hang: true };
    let by_hand = ByHand::new(&data_dir().join(TASK_DIR), &task, 0);
    let oplock = Oplock::take(&by_hand.file).unwrap();
    let release = async {
        while !oplock.is_waited_for(Duration::ZERO) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tokio::time::sleep(SETUP_LIMIT + GRACE / 3).await;
        drop(oplock);
        Instant::now()
    };
    let ((messages, code), released) = tokio::join!(by_hand.run(), release);
    // Neither progress of the task nor a result.
    assert!(
        matches!(messages[..], [] | [HelperMessage::Hello { .. }]),
        "{messages:?}"
    );
    assert_eq!(code, CANCELLED);
    (!messages.is_empty(), released.elapsed())
}

#[test]
fn stuck_copy_does_not_keep_the_helper_or_its_files() {
    let temp = Temp::new();
    temp.dir(r"S.partial\drivers");
    let oplock = Oplock::take(&temp.path.join("stuck")).unwrap();
    let log = HelperLog::new();
    let mut main = Main::start(&own_exe(), "copy", &temp.path);
    let task = main.value("task");
    let helper = main.helper();
    assert!(oplock.is_waited_for(LONG), "the copy did not start");
    let staging = temp.path.join("staging");
    assert!(staging.join(r"pkg\a.inf").is_file());
    main.kill();
    log.assert_cancelled(&helper);
    assert!(!staging.exists());
    fs::remove_file(task).unwrap();
}

#[tokio::test]
async fn stuck_copy_in_this_process_is_given_up() {
    let temp = Temp::new();
    temp.dir(r"S.partial\drivers");
    let oplock = Oplock::take(&temp.path.join("stuck")).unwrap();
    let (events, _received) = unbounded_channel();
    let cancel = CancellationToken::new();
    let task = stuck_export(&temp.path);
    let run = run_here(&task, &events, &cancel);
    let stop = async {
        while !oplock.is_waited_for(Duration::ZERO) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        cancel.cancel();
    };
    let both = async { tokio::join!(run, stop) };
    let (result, ()) = tokio::time::timeout(LONG, both).await.unwrap();
    assert_eq!(result, Err(ElevationError::Cancelled));
    assert!(!temp.path.join("staging").exists());
    // The runtime of the test waits for its threads.
    drop(oplock);
}

/// A watchdog of this process that reports instead of ending it.
fn watchdog(limit: Duration, stop: &CancellationToken) -> (Watchdog, Receiver<()>) {
    let (sender, ended) = channel();
    let caller = Arc::new(Caller::current().unwrap());
    let log = Log::start(Arc::clone(&caller), None);
    let end = move || {
        let _ = sender.send(());
    };
    let watchdog =
        Watchdog::start(caller, stop.clone(), Cleanup::default(), log, limit, end).unwrap();
    (watchdog, ended)
}

#[test]
fn watchdog_leaves_a_long_task_and_a_normal_exit_alone() {
    let stop = CancellationToken::new();
    let short = Duration::from_millis(500);
    let limit = Duration::from_secs(1);
    let (long, long_ended) = watchdog(limit, &stop);
    assert!(long.extend(Duration::from_secs(600)));
    // Stopped, and finished within the grace period.
    let stopped = CancellationToken::new();
    stopped.cancel();
    let (normal, normal_ended) = watchdog(short, &stopped);
    std::thread::sleep(short);
    normal.finish();
    // The thread is gone, not only silent: the sender is dropped.
    assert!(normal_ended.recv_timeout(LONG).is_err());

    std::thread::sleep(limit + GRACE);
    assert!(long_ended.try_recv().is_err());
    let start = Instant::now();
    stop.cancel();
    long_ended.recv_timeout(LONG).unwrap();
    assert!(start.elapsed() >= GRACE);
}

#[test]
fn deadline_cannot_be_extended_once_it_has_passed() {
    let stop = CancellationToken::new();
    let (watchdog, ended) = watchdog(Duration::ZERO, &stop);
    // At once, before the thread has looked at the deadline, and in the grace period.
    assert!(!watchdog.extend(LONG));
    std::thread::sleep(GRACE / 3);
    assert!(!watchdog.extend(LONG));
    assert!(ended.try_recv().is_err());
    watchdog.finish();
}

#[test]
fn finish_does_not_return_once_the_watchdog_ends_the_process() {
    let stop = CancellationToken::new();
    let (watchdog, ended) = watchdog(Duration::ZERO, &stop);
    ended.recv_timeout(LONG).unwrap();
    // This thread stays parked until the test program exits.
    let finish = std::thread::spawn(move || watchdog.finish());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!finish.is_finished());
}

#[tokio::test]
async fn log_is_a_regular_file_at_its_own_path() {
    let temp = Temp::new();
    let logs = temp.dir("logs");
    let path = logs.join("a.log");
    for _ in 0..2 {
        let mut log = open(&temp.caller, &path).unwrap();
        log.write_all(b"x").unwrap();
    }
    assert_eq!(fs::read(&path).unwrap(), b"xx");

    assert!(open(&temp.caller, &temp.dir(r"logs\folder")).is_err());
    let link = temp.path.join("link");
    junction(&link, &logs);
    assert!(open(&temp.caller, &link.join("a.log")).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"xx");

    let name = format!("savekeeper-log-test-{}", std::process::id());
    let _server = create_pipe(&name).unwrap();
    assert!(open(&temp.caller, Path::new(&pipe_path(&name))).is_err());
}
