//! A caller that ends before the task starts (SPEC-14 §4.5.3): code 2, and the task does
//! not start.
//!
//! Normally the pipe closes together with its process, and what the helper sees first is
//! a matter of time. Here the test has a second handle of the pipe, so the pipe outlives
//! the process that created it and the helper always finds a caller that has ended.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::guard_tests::Temp;
use super::helper::{pipe_name, TASK_DIR};
use super::protocol_tests::*;
use super::test_os::{copy_handle, Oplock};
use super::watchdog_tests::{own_exe, stuck_export, HelperLog, Main};
use super::*;
use crate::win::process::ProcessJob;

/// A main process with a task file, and its pipe, which this test keeps open.
struct Serving {
    main: Main,
    file: PathBuf,
    pipe: String,
    _server: OwnedHandle,
}

impl Serving {
    fn new(task: &ElevatedTask) -> Self {
        let id = new_id();
        let pipe = pipe_name(id);
        let main = Main::start(&own_exe(), "serve", Path::new(&pipe));
        let server = main.value("pipe").parse().unwrap();
        let _server = copy_handle(&main.child, server).unwrap();
        let (file, _) = write_task(&data_dir().join(TASK_DIR), id, task, 0, main.child.id());
        Self {
            main,
            file,
            pipe,
            _server,
        }
    }

    /// Starts the helper; the job kills it if the test fails.
    fn helper(&self) -> (OwnedHandle, ProcessJob) {
        let job = ProcessJob::new().unwrap();
        let helper = spawn_helper(&self.file, &self.pipe);
        job.assign(helper.id()).unwrap();
        (helper.into(), job)
    }
}

#[test]
fn caller_that_ended_before_its_check_is_not_a_refusal() {
    let log = HelperLog::new();
    let mut serving = Serving::new(&ElevatedTask::Noop { hang: true });
    serving.main.kill();
    let (helper, _job) = serving.helper();
    log.assert_cancelled(&helper);
    let lines = log.of(&helper);
    assert!(!lines.contains("refused"), "{lines}");
    assert!(!lines.contains("task test"), "{lines}");
    fs::remove_file(&serving.file).unwrap();
}

#[test]
fn task_does_not_start_after_its_caller_has_ended() {
    let temp = Temp::new();
    temp.dir(r"S.partial\drivers");
    // The first thing the task opens.
    let started = Oplock::take(&temp.path.join("stuck")).unwrap();
    let log = HelperLog::new();
    let mut serving = Serving::new(&stuck_export(&temp.path));
    let oplock = Oplock::take(&serving.file).unwrap();
    let (helper, _job) = serving.helper();
    log.wait_checked(&helper);
    assert!(oplock.is_waited_for(LONG), "the task file was not opened");
    serving.main.kill();
    // The helper goes on with a file that is in order.
    drop(oplock);
    log.assert_cancelled(&helper);
    assert!(!started.is_waited_for(Duration::ZERO), "the task ran");
    assert!(!temp.path.join("staging").exists());
    fs::remove_file(&serving.file).unwrap();
}
