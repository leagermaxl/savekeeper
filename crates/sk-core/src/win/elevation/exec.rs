//! Running a checked task: `pnputil` in a job object (SPEC-14 §4.5.3).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::mpsc::UnboundedSender;

use super::guard::{Action, Prepared};
use super::os::{decode_oem, system_dir, Caller};
use super::staging::{copy_as, CopyError, Note, Staging};
use super::task::Refusal;
use super::watchdog::Cleanup;
use super::{ElevatedOutcome, ElevatedTask};
use crate::win::process::ProcessJob;
use crate::CancellationToken;

/// `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP`.
const CREATION_FLAGS: u32 = 0x0800_0000 | 0x0000_0200;

/// Timeout of the export (SPEC-06 §4.3).
const EXPORT_TIMEOUT: Duration = Duration::from_secs(600);

/// Timeout of the copy to the target, which can be a slow USB drive.
const COPY_TIMEOUT: Duration = Duration::from_secs(1800);

/// Timeout of the installation: every package is copied into the driver store.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(1800);

const PNPUTIL: &str = "pnputil.exe";

/// Time between two progress messages.
const PROGRESS_INTERVAL: Duration = Duration::from_secs(2);

/// How long to wait for a killed process to end.
const REAP_TIMEOUT: Duration = Duration::from_secs(5);

/// Collected end of each output stream.
const OUTPUT_TAIL: usize = 32 * 1024;

/// Exit codes of `pnputil /add-driver` that are not failures: done, the driver is already
/// the best one (`ERROR_NO_MORE_ITEMS`), a restart is needed or started.
const RESTORE_OK: [i32; 4] = [0, 259, 3010, 1641];

/// Why a started task has no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TaskError {
    /// Not started: a check of SPEC-14 §4.5.3 failed.
    Refused(Refusal),
    Cancelled,
    Failed(String),
}

/// The longest time a task may run.
pub(super) fn timeout(task: &ElevatedTask) -> Duration {
    match task {
        ElevatedTask::RestoreDrivers { .. } => RESTORE_TIMEOUT,
        _ => EXPORT_TIMEOUT + COPY_TIMEOUT,
    }
}

/// A console program of Windows: name in System32 and arguments.
#[derive(Debug)]
pub(super) struct Tool {
    pub(super) name: &'static str,
    pub(super) args: Vec<OsString>,
    pub(super) timeout: Duration,
}

struct ToolOutput {
    code: i32,
    tail: String,
}

impl ToolOutput {
    fn failure(&self, tool: &Tool) -> TaskError {
        TaskError::Failed(format!(
            "{} exited with code {}: {}",
            tool.name,
            self.code,
            self.tail.trim()
        ))
    }

    fn outcome(self, files: Vec<PathBuf>) -> ElevatedOutcome {
        ElevatedOutcome {
            exit_code: self.code,
            stdout_tail: self.tail,
            files,
        }
    }
}

/// Runs a checked task until it ends or `stop` is cancelled.
pub(super) async fn execute(
    prepared: Prepared,
    caller: &Arc<Caller>,
    stop: &CancellationToken,
    cleanup: &Cleanup,
    notes: UnboundedSender<Note>,
) -> Result<ElevatedOutcome, TaskError> {
    let (tool, ok_codes) = match &prepared.action {
        // Unit tests must never change the drivers of the machine they run on.
        Action::Export { .. } | Action::Restore { .. } if cfg!(test) => {
            let text = "unit tests do not run pnputil";
            return Err(TaskError::Failed(text.to_owned()));
        }
        Action::Export { .. } => {
            let staging = Staging::create(cleanup, notes.clone()).map_err(TaskError::Refused)?;
            let tool = export_tool(staging.path());
            return export(prepared, staging, tool, caller, stop, notes, |_| {}).await;
        }
        Action::Restore { dir } => (restore_tool(dir), &RESTORE_OK[..]),
        #[cfg(test)]
        Action::Noop { hang } => (noop_tool(*hang), &[0][..]),
        #[cfg(test)]
        Action::FakeExport { staging, stuck, .. } => {
            let (staging, tool, open) =
                super::staging_tests::fake_export(staging, stuck, caller, cleanup, &notes);
            return export(prepared, staging, tool, caller, stop, notes, open).await;
        }
    };
    let output = run_tool(&tool, stop, cleanup, |pid| {
        progress(&notes, format!("{} is running (pid {pid})", tool.name));
    })
    .await?;
    if !ok_codes.contains(&output.code) {
        return Err(output.failure(&tool));
    }
    Ok(output.outcome(Vec::new()))
}

/// Runs the export into `staging` and copies the files to the checked folder with the
/// rights of the caller. `staging` is removed however this ends; if a file call never
/// returns, whoever waits for this removes it through its [`Cleanup`].
pub(super) async fn export(
    prepared: Prepared,
    staging: Staging,
    tool: Tool,
    caller: &Arc<Caller>,
    stop: &CancellationToken,
    notes: UnboundedSender<Note>,
    mut before_file: impl FnMut(&Path) + Send + 'static,
) -> Result<ElevatedOutcome, TaskError> {
    let out_dir = match &prepared.action {
        Action::Export { out_dir } => out_dir.clone(),
        #[cfg(test)]
        Action::FakeExport { out_dir, .. } => out_dir.clone(),
        _ => return Err(TaskError::Failed("not an export".to_owned())),
    };
    let output = run_tool(&tool, stop, staging.cleanup(), |_| {
        let count = staging.count_dirs();
        progress(&notes, format!("{count} driver packages exported"));
    })
    .await?;

    // Cancelled also when this future is dropped: the thread below must not go on.
    let copy_stop = stop.child_token();
    let _stop_on_drop = copy_stop.clone().drop_guard();
    let copied = Arc::new(AtomicU64::new(0));
    let mut copy = {
        let (caller, copied, stop) = (Arc::clone(caller), Arc::clone(&copied), copy_stop.clone());
        // A thread of its own keeps this one free for the pipe. It owns the handles that
        // hold the folders, so they live as long as the copy.
        tokio::task::spawn_blocking(move || {
            let mut last = PathBuf::new();
            let result = copy_as(&caller, staging.path(), &out_dir, &stop, &mut |file| {
                if last != file {
                    last = file.to_path_buf();
                    before_file(file);
                    copied.fetch_add(1, Ordering::Relaxed);
                }
            });
            // Removed here: it may take seconds. The marker goes last.
            drop(staging);
            drop(prepared);
            result
        })
    };
    let mut ticks = tokio::time::interval(PROGRESS_INTERVAL);
    let deadline = tokio::time::sleep(COPY_TIMEOUT);
    tokio::pin!(deadline);
    let mut timed_out = false;
    let result = loop {
        tokio::select! {
            result = &mut copy => break result,
            () = &mut deadline, if !timed_out => {
                timed_out = true;
                copy_stop.cancel();
            }
            _ = ticks.tick() => {
                let count = copied.load(Ordering::Relaxed);
                progress(&notes, format!("{count} driver files copied"));
            }
        }
    };
    let files = match result {
        Ok(Ok(files)) => files,
        Ok(Err(CopyError::Stopped)) if timed_out => {
            return Err(TaskError::Failed("the copy timed out".to_owned()));
        }
        Ok(Err(CopyError::Stopped)) => return Err(TaskError::Cancelled),
        Ok(Err(CopyError::Failed(text))) => {
            return Err(TaskError::Failed(format!("copy of the drivers: {text}")));
        }
        Err(_) => return Err(TaskError::Failed("the copy crashed".to_owned())),
    };
    // Some packages were exported: a success with a warning, as in SPEC-06 §4.3.
    if output.code != 0 && files.is_empty() {
        return Err(output.failure(&tool));
    }
    Ok(output.outcome(files))
}

fn progress(notes: &UnboundedSender<Note>, text: String) {
    // Nobody listening is not an error.
    let _ = notes.send(Note::Progress(text));
}

fn export_tool(target: &Path) -> Tool {
    Tool {
        name: PNPUTIL,
        args: vec!["/export-driver".into(), "*".into(), target.into()],
        timeout: EXPORT_TIMEOUT,
    }
}

fn restore_tool(dir: &Path) -> Tool {
    Tool {
        name: PNPUTIL,
        args: vec![
            "/add-driver".into(),
            dir.join("*.inf").into(),
            "/subdirs".into(),
            "/install".into(),
        ],
        timeout: RESTORE_TIMEOUT,
    }
}

#[cfg(test)]
fn noop_tool(hang: bool) -> Tool {
    let count = if hang { "600" } else { "1" };
    Tool {
        name: "PING.EXE",
        args: ["-n", count, "127.0.0.1"].map(OsString::from).to_vec(),
        timeout: EXPORT_TIMEOUT,
    }
}

/// Runs a program of System32 by its full path, without a window and with a fixed
/// environment: a user can set any variable for elevated processes. The whole process
/// tree dies on a stop, on a timeout and with this process (job object).
async fn run_tool(
    tool: &Tool,
    stop: &CancellationToken,
    cleanup: &Cleanup,
    mut on_tick: impl FnMut(u32),
) -> Result<ToolOutput, TaskError> {
    let failed =
        |what: &str, e: io::Error| TaskError::Failed(format!("{}: {what}: {e}", tool.name));
    if stop.is_cancelled() {
        return Err(TaskError::Cancelled);
    }
    let system = system_dir().map_err(|e| failed("System32", e))?;
    let job = Arc::new(ProcessJob::new().map_err(|e| failed("job object", e))?);
    let _slot = cleanup.set_job(&job);
    let mut child = Command::new(system.join(tool.name))
        .args(&tool.args)
        .current_dir(&system)
        .env_clear()
        .envs(environment(&system))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATION_FLAGS)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| failed("start", e))?;
    let pid = child.id().unwrap_or_default();
    if let Err(e) = job.assign(pid) {
        let _ = child.start_kill();
        return Err(failed("job object", e));
    }
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());

    let mut ticks = tokio::time::interval(PROGRESS_INTERVAL);
    let result = {
        let work = async {
            let wait = async {
                let status = child.wait().await;
                // Children left behind would keep the output open.
                let _ = job.terminate();
                status
            };
            tokio::join!(wait, read_tail(stdout), read_tail(stderr))
        };
        tokio::pin!(work);
        let deadline = tokio::time::sleep(tool.timeout);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                biased;
                () = stop.cancelled() => break Err(TaskError::Cancelled),
                () = &mut deadline => {
                    break Err(TaskError::Failed(format!("{} timed out", tool.name)));
                }
                done = &mut work => break Ok(done),
                _ = ticks.tick() => on_tick(pid),
            }
        }
    };
    let (status, out, err) = match result {
        Ok(done) => done,
        Err(error) => {
            let _ = job.terminate();
            let _ = tokio::time::timeout(REAP_TIMEOUT, child.wait()).await;
            return Err(error);
        }
    };
    let status = status.map_err(|e| failed("wait", e))?;
    let mut tail = decode_oem(&out);
    if !err.is_empty() {
        tail.push('\n');
        tail.push_str(&decode_oem(&err));
    }
    Ok(ToolOutput {
        code: status.code().unwrap_or(-1),
        tail,
    })
}

/// What console tools of Windows need, from the real System32.
fn environment(system: &Path) -> Vec<(&'static str, PathBuf)> {
    let windows = system.parent().unwrap_or(system);
    let drive: PathBuf = windows.components().take(1).collect();
    vec![
        ("SystemRoot", windows.to_path_buf()),
        ("windir", windows.to_path_buf()),
        ("SystemDrive", drive),
        ("PATH", system.to_path_buf()),
        ("TEMP", windows.join("Temp")),
        ("TMP", windows.join("Temp")),
    ]
}

/// Reads to the end and keeps the last [`OUTPUT_TAIL`] bytes. A read error ends the
/// output: the exit code decides about the result.
async fn read_tail(reader: Option<impl AsyncRead + Unpin>) -> Vec<u8> {
    let mut tail = Vec::new();
    let Some(mut reader) = reader else {
        return tail;
    };
    let mut buf = [0u8; 4096];
    while let Ok(n @ 1..) = reader.read(&mut buf).await {
        tail.extend_from_slice(&buf[..n]);
        if tail.len() > 2 * OUTPUT_TAIL {
            tail.drain(..tail.len() - OUTPUT_TAIL);
        }
    }
    tail.drain(..tail.len().saturating_sub(OUTPUT_TAIL));
    tail
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pnputil_arguments() {
        assert_eq!(
            export_tool(Path::new(r"E:\a b.partial\d")).args,
            ["/export-driver", "*", r"E:\a b.partial\d"]
        );
        assert_eq!(
            restore_tool(Path::new(r"E:\b\system\drivers")).args,
            [
                "/add-driver",
                r"E:\b\system\drivers\*.inf",
                "/subdirs",
                "/install"
            ]
        );
    }

    #[test]
    fn environment_ignores_variables() {
        let vars = environment(Path::new(r"C:\Windows\System32"));
        assert!(vars.contains(&("SystemRoot", r"C:\Windows".into())));
        assert!(vars.contains(&("SystemDrive", "C:".into())));
        assert!(vars.contains(&("PATH", r"C:\Windows\System32".into())));
    }

    #[tokio::test]
    async fn only_the_tail_of_the_output_is_kept() {
        let mut data = vec![b'a'; 5 * OUTPUT_TAIL];
        data.extend(b"end");
        let tail = read_tail(Some(&data[..])).await;
        assert_eq!(tail.len(), OUTPUT_TAIL);
        assert!(tail.ends_with(b"aend"));
        assert_eq!(read_tail(Some(&b"short"[..])).await, b"short");
    }
}
