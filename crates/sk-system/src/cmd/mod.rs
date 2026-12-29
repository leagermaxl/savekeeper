//! Running external processes (SPEC-06 §4.6, FR-06-04).
//!
//! [`Cmd`] starts a program without a console window, puts it into a kill-on-close Job
//! Object (so cancellation and timeouts kill the whole tree), limits the collected output
//! and decodes it from the OEM code page. Exporters call processes through
//! [`CmdRunner`] so tests can replace them with a fake (SPEC-06 §6).

mod decode;
mod lines;
mod runner;

#[cfg(test)]
mod tests;

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sk_core::win::process::ProcessJob;
use sk_core::CancellationToken;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};

use crate::error::ExportError;

pub use decode::OutputEncoding;
pub use runner::block_on;
#[cfg(test)]
pub(crate) use runner::FakeCmdRunner;
pub(crate) use runner::{run_blocking, CmdRunner, SystemCmdRunner};

/// Default timeout of a process (FR-06-04).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// Maximum collected size of stdout and of stderr each; the rest is discarded
/// (SPEC-06 §4.6 item 5).
pub const OUTPUT_LIMIT: usize = 16 * 1024 * 1024;

/// How long to wait for a killed process to be reaped.
const REAP_TIMEOUT: Duration = Duration::from_secs(2);

/// How long the output is read after the end of a process whose descendants may go on: they may
/// hold its pipes open.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

/// Longest piece of stderr written to the log on failure.
const LOG_STDERR_CHARS: usize = 2000;

/// `CREATE_NO_WINDOW`: no console window flashes when called from the GUI.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// `CREATE_NEW_PROCESS_GROUP`: Ctrl+C of the user's terminal does not reach the child.
#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// An external command: program, arguments, timeout, working directory and environment.
///
/// The program should be given by its full path (`{WINDIR}\System32\reg.exe`), not
/// looked up in `PATH` (SPEC-06 §4.6 item 3).
#[derive(Debug, Clone)]
pub struct Cmd {
    program: OsString,
    args: Vec<OsString>,
    timeout: Duration,
    cwd: Option<PathBuf>,
    env: Vec<(OsString, OsString)>,
    /// Inherited variables removed from the environment of the process.
    env_removed: Vec<OsString>,
    encoding: OutputEncoding,
    keeps_descendants: bool,
}

/// Result of a finished process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CmdOutput {
    /// Exit code; `-1` when there is none (killed by a signal outside Windows).
    pub code: i32,
    /// Decoded standard output.
    pub stdout: String,
    /// Decoded standard error.
    pub stderr: String,
    /// `true` when stdout or stderr exceeded [`OUTPUT_LIMIT`] and the rest was discarded.
    pub truncated: bool,
}

impl Cmd {
    /// A command running `program` with no arguments and [`DEFAULT_TIMEOUT`].
    pub fn new(program: &str) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            timeout: DEFAULT_TIMEOUT,
            cwd: None,
            env: Vec::new(),
            env_removed: Vec::new(),
            encoding: OutputEncoding::default(),
            keeps_descendants: false,
        }
    }

    /// Appends arguments. Each one is passed as is, without shell interpretation.
    pub fn args<I: IntoIterator<Item = S>, S: AsRef<OsStr>>(mut self, a: I) -> Self {
        self.args
            .extend(a.into_iter().map(|s| s.as_ref().to_os_string()));
        self
    }

    /// Sets the timeout after which the process tree is killed and
    /// [`ExportError::Timeout`] is returned.
    pub fn timeout(mut self, d: Duration) -> Self {
        self.timeout = d;
        self
    }

    /// Sets the working directory of the process.
    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }

    /// Adds or overrides an environment variable of the process.
    pub fn env(mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> Self {
        self.env
            .push((key.as_ref().to_os_string(), value.as_ref().to_os_string()));
        self
    }

    /// Removes an inherited environment variable from the process; variables set with
    /// [`env`](Self::env) are kept.
    pub(crate) fn env_remove(mut self, key: impl AsRef<OsStr>) -> Self {
        self.env_removed.push(key.as_ref().to_os_string());
        self
    }

    /// Sets the encoding of the output; [`OutputEncoding::Oem`] by default.
    pub fn encoding(mut self, encoding: OutputEncoding) -> Self {
        self.encoding = encoding;
        self
    }

    /// Leaves the descendants of the process alone when it ends by itself; a timeout and a
    /// cancellation still kill all of them. For installers, which may go on after the program
    /// that has started them, or start the installed program (SPEC-06 §4.6 item 2).
    pub(crate) fn keep_descendants(mut self) -> Self {
        self.keeps_descendants = true;
        self
    }

    /// Whether [`keep_descendants`](Self::keep_descendants) is set (tests).
    #[cfg(test)]
    pub(crate) fn keeps_descendants(&self) -> bool {
        self.keeps_descendants
    }

    /// The program to run.
    pub fn get_program(&self) -> &OsStr {
        &self.program
    }

    /// The arguments of the program.
    pub fn get_args(&self) -> &[OsString] {
        &self.args
    }

    /// The environment variables added to the process (fake runners in tests check them).
    #[cfg(test)]
    pub(crate) fn get_envs(&self) -> &[(OsString, OsString)] {
        &self.env
    }

    /// The inherited environment variables removed from the process (tests).
    #[cfg(test)]
    pub(crate) fn get_env_removed(&self) -> &[OsString] {
        &self.env_removed
    }

    /// The timeout of the process (fake runners in tests check it).
    #[cfg(test)]
    pub(crate) fn get_timeout(&self) -> Duration {
        self.timeout
    }

    /// Runs the command to completion and collects its output.
    ///
    /// A non-zero exit code is not an error: it is returned in [`CmdOutput::code`].
    /// Errors: [`ExportError::Timeout`] and [`ExportError::Cancelled`] after the process
    /// tree has been killed, [`ExportError::Io`] when the process cannot be started.
    pub async fn run(self, cancel: &CancellationToken) -> Result<CmdOutput, ExportError> {
        self.run_observed(cancel, |_| {}).await
    }

    /// [`run`](Self::run) that gives every line of stdout to `on_line` when it ends. A line
    /// also ends at a carriage return, which programs use to redraw it.
    pub(crate) async fn run_lines(
        self,
        cancel: &CancellationToken,
        on_line: OnLine<'_>,
    ) -> Result<CmdOutput, ExportError> {
        let mut lines = lines::Splitter::new(self.encoding, on_line);
        self.run_with(cancel, |_| {}, &mut |chunk| lines.push(chunk))
            .await
    }

    /// [`run`](Self::run) that reports the pid of the started process (for tests).
    pub(crate) async fn run_observed(
        self,
        cancel: &CancellationToken,
        on_spawn: impl FnOnce(u32),
    ) -> Result<CmdOutput, ExportError> {
        self.run_with(cancel, on_spawn, &mut |_| {}).await
    }

    async fn run_with(
        self,
        cancel: &CancellationToken,
        on_spawn: impl FnOnce(u32),
        on_stdout: OnChunk<'_>,
    ) -> Result<CmdOutput, ExportError> {
        if cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        let started = Instant::now();
        let job = ProcessJob::new()?;
        let mut child = self.command().spawn()?;
        if let Some(pid) = child.id() {
            if let Err(err) = job.assign(pid) {
                // The process still runs; only a cancellation may leave its children behind.
                tracing::warn!(command = %self.log_command(), error = %err, "cannot assign process to job object");
            }
            on_spawn(pid);
        }
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        // Set when the process has ended by itself and its descendants may go on: from then on
        // nothing is killed, and its result counts.
        let is_released = AtomicBool::new(false);
        let outcome = {
            let child = &mut child;
            let (job, is_released) = (&job, &is_released);
            let keeps = self.keeps_descendants;
            let work = async move {
                let mut ignored = |_: &[u8]| {};
                let drained = CancellationToken::new();
                let readers = async {
                    tokio::join!(
                        read_limited(stdout, OUTPUT_LIMIT, on_stdout, &drained),
                        read_limited(stderr, OUTPUT_LIMIT, &mut ignored, &drained)
                    )
                };
                let wait = async {
                    let status = child.wait().await;
                    if keeps {
                        is_released.store(true, Ordering::Relaxed);
                        if let Err(err) = job.release() {
                            tracing::warn!(error = %err, "cannot release job object");
                        }
                    } else {
                        // Descendants left behind may keep the pipes open: end them so the
                        // readers see EOF. Closing the job at return would kill them anyway.
                        let _ = job.terminate();
                    }
                    status
                };
                tokio::pin!(readers, wait);
                let status = tokio::select! {
                    (out, err) = &mut readers => return (wait.await, out, err),
                    status = &mut wait => status,
                };
                if keeps {
                    tokio::select! {
                        (out, err) = &mut readers => return (status, out, err),
                        // The rest is the output of a descendant.
                        () = tokio::time::sleep(DRAIN_TIMEOUT) => drained.cancel(),
                    }
                }
                let (out, err) = readers.await;
                (status, out, err)
            };
            let unless_released = || async {
                if is_released.load(Ordering::Relaxed) {
                    std::future::pending::<()>().await;
                }
            };
            let cancelled = async {
                cancel.cancelled().await;
                unless_released().await;
            };
            let timeout = async {
                tokio::time::sleep(self.timeout).await;
                unless_released().await;
            };
            tokio::select! {
                biased;
                () = cancelled => Outcome::Cancelled,
                () = timeout => Outcome::Timeout,
                done = work => Outcome::Finished(done),
            }
        };

        let elapsed_ms = started.elapsed().as_millis();
        let (status, out, err) = match outcome {
            Outcome::Finished(done) => done,
            Outcome::Timeout | Outcome::Cancelled => {
                kill(&job, &mut child).await;
                let error = match outcome {
                    Outcome::Timeout => ExportError::Timeout,
                    _ => ExportError::Cancelled,
                };
                tracing::warn!(command = %self.log_command(), elapsed_ms, %error, "process killed");
                return Err(error);
            }
        };
        let status = status?;
        let (out, out_truncated) = out?;
        let (err, err_truncated) = err?;
        let output = CmdOutput {
            code: exit_code(status),
            stdout: decode::decode(&out, self.encoding),
            stderr: decode::decode(&err, self.encoding),
            truncated: out_truncated || err_truncated,
        };
        if output.code == 0 {
            tracing::debug!(command = %self.log_command(), code = output.code, elapsed_ms, truncated = output.truncated, "process finished");
        } else {
            let stderr: String = output.stderr.chars().take(LOG_STDERR_CHARS).collect();
            tracing::warn!(command = %self.log_command(), code = output.code, elapsed_ms, truncated = output.truncated, %stderr, "process failed");
        }
        Ok(output)
    }

    /// Program and arguments for the log, separated by spaces. Formatted with `Display`
    /// (`%`): the log writer replaces known-folder paths by matching the raw path, and
    /// `Debug` would double every backslash (SPEC-06 §4.6 item 6, SPEC-01 §4.8.3).
    fn log_command(&self) -> String {
        std::iter::once(&self.program)
            .chain(&self.args)
            .map(|part| part.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The `tokio` command: no window, own process group, piped output, no stdin.
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(cwd) = &self.cwd {
            command.current_dir(cwd);
        }
        for key in &self.env_removed {
            command.env_remove(key);
        }
        for (key, value) in &self.env {
            command.env(key, value);
        }
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
        command
    }
}

/// Collected bytes of one output stream and whether some were discarded.
type Captured = std::io::Result<(Vec<u8>, bool)>;

/// How waiting for the process ended.
enum Outcome {
    /// Exit status, stdout and stderr.
    Finished((std::io::Result<ExitStatus>, Captured, Captured)),
    Timeout,
    Cancelled,
}

/// Kills the process tree and reaps the process.
async fn kill(job: &ProcessJob, child: &mut Child) {
    if let Err(err) = job.terminate() {
        tracing::warn!(error = %err, "cannot terminate job object");
    }
    // Outside Windows (or if the job was not assigned) kill at least the process itself.
    let _ = child.start_kill();
    let _ = tokio::time::timeout(REAP_TIMEOUT, child.wait()).await;
}

/// Called with a line of output.
pub(crate) type OnLine<'a> = &'a (dyn Fn(&str) + Send + Sync);

/// Called with a piece of raw output.
type OnChunk<'a> = &'a mut (dyn FnMut(&[u8]) + Send);

/// Reads `reader` to the end or until `stop`, keeping at most `limit` bytes; the flag tells
/// whether anything was discarded. `on_chunk` gets everything. Reading continues past the limit
/// so the child never blocks on a full pipe.
async fn read_limited<R: AsyncRead + Unpin>(
    reader: Option<R>,
    limit: usize,
    on_chunk: OnChunk<'_>,
    stop: &CancellationToken,
) -> Captured {
    let mut data = Vec::new();
    let mut truncated = false;
    let Some(mut reader) = reader else {
        return Ok((data, truncated));
    };
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = tokio::select! {
            biased;
            read = reader.read(&mut buf) => read?,
            () = stop.cancelled() => break,
        };
        if n == 0 {
            break;
        }
        on_chunk(&buf[..n]);
        let keep = n.min(limit.saturating_sub(data.len()));
        data.extend_from_slice(&buf[..keep]);
        truncated |= keep < n;
    }
    Ok((data, truncated))
}

fn exit_code(status: ExitStatus) -> i32 {
    status.code().unwrap_or(-1)
}
