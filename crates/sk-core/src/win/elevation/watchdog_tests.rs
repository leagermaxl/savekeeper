//! The helper ends when its caller is gone, even while a file call never returns
//! (SPEC-14 §4.5.3). The stuck calls are real: see [`Oplock`].

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::mpsc::unbounded_channel;

use super::broker::create_pipe;
use super::guard_tests::{junction, Temp};
use super::helper::{pipe_path, TASK_DIR};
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

/// Starts the helper for the main process below and says so. In the mode `pause` it
/// first shows the task file and waits for a line of the test.
fn launch(task: &Path, pipe: &str) -> Result<OwnedHandle, RunasError> {
    let [_, mode, _] = harness_values().unwrap();
    if mode == "pause" {
        println!("\n(task {})", task.display());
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
fn stuck_export(base: &Path) -> ElevatedTask {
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
struct Main {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    _job: ProcessJob,
}

impl Main {
    fn start(exe: &Path, mode: &str, base: &Path) -> Self {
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
    fn value(&self, name: &str) -> String {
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

    fn kill(&mut self) {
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

fn own_exe() -> PathBuf {
    std::env::current_exe().unwrap()
}

/// Deletes the task file a killed main process has left.
fn remove_task_of(main: &Main) {
    for entry in fs::read_dir(data_dir().join(TASK_DIR)).unwrap() {
        let path = entry.unwrap().path();
        // Other tests delete their files at the same time.
        let text = fs::read_to_string(&path).unwrap_or_default();
        let task: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        if task["parent_pid"] == main.child.id() {
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn helper_stops_when_the_main_process_dies() {
    let mut main = Main::start(&own_exe(), "noop", Path::new("-"));
    let helper = main.helper();
    let ping = main.value("ping").parse().unwrap();
    assert!(is_ping(ping));
    main.kill();
    assert_eq!(wait_exit(&helper), CANCELLED);
    wait_gone(ping);
    remove_task_of(&main);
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
    let mut main = Main::start(&own_exe(), "pause", Path::new("-"));
    let task = PathBuf::from(main.value("task"));
    let oplock = Oplock::take(&task).unwrap();
    main.go_on();
    let helper = main.helper();
    assert!(oplock.is_waited_for(LONG), "the task file was not opened");
    assert_eq!(exit_code(&helper).unwrap(), None);
    main.kill();
    assert_eq!(wait_exit(&helper), CANCELLED);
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
    let start = Instant::now();
    let helper = spawn_helper(&by_hand.file, &by_hand.pipe);
    job.assign(helper.id()).unwrap();
    assert_eq!(wait_exit(&helper.into()), CANCELLED);
    assert!(start.elapsed() >= SETUP_LIMIT + GRACE);
    drop(oplock);
    fs::remove_file(&by_hand.file).unwrap();
}

/// The preparation ends after its deadline, but before the watchdog ends the process.
#[tokio::test]
async fn late_task_is_not_started() {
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
        matches!(messages[..], [HelperMessage::Hello { .. }]),
        "{messages:?}"
    );
    assert_eq!(code, CANCELLED);
    // By itself, not by the watchdog.
    assert!(released.elapsed() < GRACE / 2);
}

#[test]
fn stuck_copy_does_not_keep_the_helper_or_its_files() {
    let temp = Temp::new();
    temp.dir(r"S.partial\drivers");
    let oplock = Oplock::take(&temp.path.join("stuck")).unwrap();
    let mut main = Main::start(&own_exe(), "copy", &temp.path);
    let helper = main.helper();
    assert!(oplock.is_waited_for(LONG), "the copy did not start");
    let staging = temp.path.join("staging");
    assert!(staging.join(r"pkg\a.inf").is_file());
    main.kill();
    assert_eq!(wait_exit(&helper), CANCELLED);
    assert!(!staging.exists());
    remove_task_of(&main);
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
    let (long, long_ended) = watchdog(short, &stop);
    assert!(long.extend(Duration::from_secs(600)));
    // Stopped, and finished within the grace period.
    let stopped = CancellationToken::new();
    stopped.cancel();
    let (normal, normal_ended) = watchdog(short, &stopped);
    std::thread::sleep(short);
    normal.finish();
    // The thread is gone, not only silent: the sender is dropped.
    assert!(normal_ended.recv_timeout(LONG).is_err());

    std::thread::sleep(short + GRACE);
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
