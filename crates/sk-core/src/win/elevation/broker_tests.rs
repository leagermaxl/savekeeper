//! The main process against helpers that break the protocol. The fake helpers are
//! threads of this process.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};
use tokio::sync::mpsc::unbounded_channel;

use super::broker::{check_files, create_pipe, helper_args, LaunchFn, Limits};
use super::helper::{check_caller, open_caller, pipe_path, refusal_code};
use super::os::{Caller, RunasError};
use super::protocol_tests::{data_dir, LONG};
use super::task::Refusal;
use super::*;
use crate::win::process::ProcessJob;

/// Longer than every limit of these tests: nobody answers.
const NEVER: Duration = Duration::from_secs(120);

/// Runs `noop` against a fake helper that answers: a busy computer has time enough.
async fn run_with(launch: LaunchFn) -> Result<ElevatedOutcome, ElevationError> {
    run_limited(launch, LONG, CancellationToken::new()).await
}

/// The same with short limits, for a helper that does not answer.
async fn run_silent(launch: LaunchFn) -> Result<ElevatedOutcome, ElevationError> {
    run_limited(launch, Duration::from_secs(1), CancellationToken::new()).await
}

async fn run_limited(
    launch: LaunchFn,
    limit: Duration,
    cancel: CancellationToken,
) -> Result<ElevatedOutcome, ElevationError> {
    let broker = ShellRunasBroker {
        data_dir: data_dir(),
        launch,
        limits: Limits {
            launch: limit,
            connect: limit,
            idle: limit,
            stop: Duration::from_millis(200),
            ..Limits::default()
        },
    };
    let (events, _received) = unbounded_channel();
    broker
        .run(ElevatedTask::Noop { hang: false }, events, cancel)
        .await
}

fn own_process() -> Result<OwnedHandle, RunasError> {
    Caller::current()
        .map(Caller::into_process)
        .map_err(RunasError::Failed)
}

/// Starts a thread that talks as the helper; it gets the pipe and the nonce.
fn fake(
    task: &Path,
    pipe: &str,
    talk: fn(&mut File, &str) -> io::Result<()>,
) -> Result<OwnedHandle, RunasError> {
    let task: Value = serde_json::from_slice(&std::fs::read(task).unwrap()).unwrap();
    let nonce = task["nonce"].as_str().unwrap().to_owned();
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .open(pipe_path(pipe))
        .unwrap();
    std::thread::spawn(move || {
        // The broker may close the pipe at any time.
        let _ = talk(&mut pipe, &nonce);
        // Until the broker closes the pipe.
        let _ = pipe.read(&mut [0u8; 64]);
    });
    own_process()
}

fn say(pipe: &mut File, message: &Value) -> io::Result<()> {
    pipe.write_all(format!("{message}\n").as_bytes())
}

fn protocol(result: Result<ElevatedOutcome, ElevationError>) -> String {
    match result {
        Err(ElevationError::Protocol(text)) => text,
        other => panic!("not a protocol error: {other:?}"),
    }
}

#[tokio::test]
async fn good_and_failed_results() {
    let ok = run_with(|task, pipe| {
        fake(task, pipe, |pipe, nonce| {
            say(pipe, &json!({ "type": "hello", "nonce": nonce }))?;
            say(
                pipe,
                &json!({ "type": "result", "ok": true, "exit_code": 259, "stdout_tail": "out" }),
            )
        })
    })
    .await
    .unwrap();
    assert_eq!(ok.stdout_tail, "out");
    assert_eq!(ok.exit_code, 259);
    let no_code = run_with(|task, pipe| {
        fake(task, pipe, |pipe, nonce| {
            say(pipe, &json!({ "type": "hello", "nonce": nonce }))?;
            say(pipe, &json!({ "type": "result", "ok": true }))
        })
    });
    assert_eq!(protocol(no_code.await), "no exit code");

    let failed = run_with(|task, pipe| {
        fake(task, pipe, |pipe, nonce| {
            say(pipe, &json!({ "type": "hello", "nonce": nonce }))?;
            say(
                pipe,
                &json!({ "type": "result", "ok": false, "message": "why" }),
            )
        })
    })
    .await;
    assert_eq!(
        failed,
        Err(ElevationError::HelperFailed {
            code: 1,
            message: "why".to_owned()
        })
    );
}

#[tokio::test]
async fn nonce_must_match_and_come_first() {
    let wrong = run_with(|task, pipe| {
        fake(task, pipe, |pipe, _| {
            say(pipe, &json!({ "type": "hello", "nonce": "x" }))
        })
    });
    assert_eq!(protocol(wrong.await), "wrong nonce");
    let missing = run_with(|task, pipe| {
        fake(task, pipe, |pipe, _| {
            say(
                pipe,
                &json!({ "type": "result", "ok": true, "exit_code": 259 }),
            )
        })
    });
    assert_eq!(protocol(missing.await), "unexpected message");
    let twice = run_with(|task, pipe| {
        fake(task, pipe, |pipe, nonce| {
            say(pipe, &json!({ "type": "hello", "nonce": nonce }))?;
            say(pipe, &json!({ "type": "hello", "nonce": nonce }))
        })
    });
    assert_eq!(protocol(twice.await), "unexpected message");
}

#[tokio::test]
async fn files_the_task_does_not_write_are_an_error() {
    let result = run_with(|task, pipe| {
        fake(task, pipe, |pipe, nonce| {
            say(pipe, &json!({ "type": "hello", "nonce": nonce }))?;
            say(
                pipe,
                &json!({ "type": "result", "ok": true, "exit_code": 259, "files": [r"C:\Windows\win.ini"] }),
            )
        })
    });
    assert_eq!(protocol(result.await), "a file outside the target folder");

    let task = ElevatedTask::ExportDrivers {
        out_dir: r"E:\S.partial\d".into(),
    };
    let check = |file: &str| check_files(&task, vec![file.to_owned()]).is_ok();
    assert!(check(r"E:\S.partial\d\oem1\a.inf"));
    assert!(!check(r"E:\S.partial\d"));
    assert!(!check(r"E:\S.partial\d\..\x"));
    assert!(!check(r"E:\S.partial\dd\x"));
}

#[tokio::test]
async fn silent_helpers_time_out() {
    let mute = run_silent(|task, pipe| fake(task, pipe, |_, _| Ok(()))).await;
    assert_eq!(mute, Err(ElevationError::Timeout));
    let not_connected = run_silent(|_, _| own_process()).await;
    assert_eq!(not_connected, Err(ElevationError::Timeout));
    let no_answer_to_uac = run_silent(|_, _| {
        std::thread::sleep(NEVER);
        Err(RunasError::Denied)
    });
    assert_eq!(no_answer_to_uac.await, Err(ElevationError::Timeout));
}

#[tokio::test]
async fn cancel_works_while_nobody_answers() {
    let cancel = CancellationToken::new();
    let run = run_limited(
        |_, _| {
            std::thread::sleep(NEVER);
            Err(RunasError::Denied)
        },
        LONG,
        cancel.clone(),
    );
    let (result, ()) = tokio::join!(run, async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        cancel.cancel();
    });
    assert_eq!(result, Err(ElevationError::Cancelled));
    let before = run_limited(|_, _| panic!("started"), LONG, cancel).await;
    assert_eq!(before, Err(ElevationError::Cancelled));
}

#[tokio::test]
async fn launch_errors() {
    let denied = run_with(|_, _| Err(RunasError::Denied)).await;
    assert_eq!(denied, Err(ElevationError::Denied));
    let failed = run_with(|_, _| Err(RunasError::Failed(io::ErrorKind::NotFound.into()))).await;
    assert_eq!(failed, Err(ElevationError::Unsupported));
}

/// `cmd /C exit <code>` instead of the helper.
fn exits_with(code: &str) -> Result<OwnedHandle, RunasError> {
    let child = Command::new("cmd").args(["/C", "exit", code]).spawn();
    Ok(child.map_err(RunasError::Failed)?.into())
}

#[tokio::test]
async fn helper_that_ends_early() {
    for (launch, expected) in [
        ((|_, _| exits_with("3")) as LaunchFn, 3),
        (|_, _| exits_with("1"), 1),
    ] {
        match run_with(launch).await {
            Err(ElevationError::HelperFailed { code, .. }) => assert_eq!(code, expected),
            other => panic!("{other:?}"),
        }
    }
    // Nobody has cancelled: the watchdog of the helper.
    let stuck = run_with(|_, _| exits_with("2")).await;
    assert_eq!(stuck, Err(ElevationError::Timeout));
}

#[tokio::test]
async fn another_process_on_the_pipe_is_an_error() {
    // Ends `ping`, also when the test fails.
    static JOB: Mutex<Option<ProcessJob>> = Mutex::new(None);
    *JOB.lock().unwrap() = Some(ProcessJob::new().unwrap());
    let result = run_with(|task, pipe| {
        // The helper is `ping`, but this process connects.
        fake(task, pipe, |pipe, nonce| {
            say(pipe, &json!({ "type": "hello", "nonce": nonce }))
        })?;
        let ping = Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .map_err(RunasError::Failed)?;
        let job = JOB.lock().unwrap();
        job.as_ref().unwrap().assign(ping.id()).unwrap();
        Ok(ping.into())
    });
    let result = result.await;
    drop(JOB.lock().unwrap().take());
    assert_eq!(
        protocol(result),
        "another process has connected to the pipe"
    );
}

#[tokio::test]
async fn pipe_name_cannot_be_taken_twice() {
    let name = format!("savekeeper-test-{}", std::process::id());
    let first = create_pipe(&name).unwrap();
    assert!(create_pipe(&name).is_err());
    drop(first);
    create_pipe(&name).unwrap();
}

#[tokio::test]
async fn hopeless_tasks_are_refused_before_uac() {
    let (events, _received) = unbounded_channel();
    let run = |data_dir: &Path, task| {
        let broker = ShellRunasBroker {
            launch: |_, _| panic!("started"),
            ..ShellRunasBroker::new(data_dir)
        };
        let events = events.clone();
        async move { broker.run(task, events, CancellationToken::new()).await }
    };
    let refused = |message: &str| {
        Err(ElevationError::HelperFailed {
            code: i32::from(EXIT_REFUSED),
            message: message.to_owned(),
        })
    };
    let out_dir = data_dir().join(r"..\x");
    assert_eq!(
        run(&data_dir(), ElevatedTask::ExportDrivers { out_dir }).await,
        refused("the path is not a plain absolute path")
    );
    let elsewhere = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(
        run(elsewhere, ElevatedTask::Noop { hang: false }).await,
        refused("the task file is not in the data folder")
    );
}

#[test]
fn a_foreign_caller_is_recognized() {
    let mut ping = Command::new("ping")
        .args(["-n", "60", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let caller = Caller::open(ping.id()).unwrap();
    let own = Caller::current().unwrap();
    let exe = own.image().unwrap();
    // The refusal and the exit code of the helper.
    let check = |caller, exe| check_caller(caller, exe).map_err(|e| (refusal_code(&e), e));
    assert_eq!(check(&own, Some(&exe)), Ok(()));
    let foreign = Err((EXIT_REFUSED, Refusal::ForeignCaller));
    assert_eq!(check(&own, None), foreign);
    assert_eq!(check(&caller, Some(&exe)), foreign);
    ping.kill().unwrap();
    ping.wait().unwrap();
    assert!(!caller.is_alive());
    let ended = Err((EXIT_CANCELLED, Refusal::CallerEnded));
    assert_eq!(check(&caller, Some(&exe)), ended);
}

#[test]
fn only_a_missing_process_counts_as_an_ended_caller() {
    let open = |pid| open_caller(pid).map(|caller| caller.pid());
    let own = std::process::id();
    assert_eq!(open(own), Ok(own));
    // Process ids are multiples of 4 and never this large.
    assert_eq!(open(u32::MAX - 3), Err(Refusal::CallerEnded));
    assert!(matches!(open(0), Err(Refusal::Caller(_))));
    // `System` exists, but its token is out of reach without administrator rights.
    if !super::os::is_elevated() {
        assert!(matches!(open(4), Err(Refusal::Caller(_))));
    }
    for refusal in [Refusal::NoPipe, Refusal::Caller(String::new())] {
        assert_eq!(refusal_code(&refusal), EXIT_REFUSED);
    }
}

#[test]
fn helper_command_line() {
    let args = helper_args(Path::new(r"D:\a b\x.json"), "savekeeper-1");
    let expected = [
        "--elevated-helper",
        r"D:\a b\x.json",
        "--pipe",
        "savekeeper-1",
    ];
    assert_eq!(args, expected.map(OsString::from));
}
