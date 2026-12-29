//! Process abstraction for exporters (SPEC-06 §6): the real runner and a test fake.

use std::future::Future;

use async_trait::async_trait;
use sk_core::CancellationToken;

use super::{Cmd, CmdOutput, OnLine};
use crate::error::ExportError;

/// Runs external commands for exporters; replaced by [`FakeCmdRunner`] in tests so that
/// exporters can be tested without Windows.
#[async_trait]
pub(crate) trait CmdRunner: Send + Sync {
    /// Runs `cmd` to completion, as [`Cmd::run`] does.
    async fn run(&self, cmd: Cmd, cancel: &CancellationToken) -> Result<CmdOutput, ExportError>;

    /// [`run`](Self::run) that gives the lines of stdout to `on_line`, as
    /// [`Cmd::run_lines`] does; here all of them at the end.
    async fn run_lines(
        &self,
        cmd: Cmd,
        cancel: &CancellationToken,
        on_line: OnLine<'_>,
    ) -> Result<CmdOutput, ExportError> {
        let output = self.run(cmd, cancel).await?;
        output.stdout.lines().for_each(on_line);
        Ok(output)
    }
}

/// The real runner: [`Cmd::run`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SystemCmdRunner;

#[async_trait]
impl CmdRunner for SystemCmdRunner {
    async fn run(&self, cmd: Cmd, cancel: &CancellationToken) -> Result<CmdOutput, ExportError> {
        cmd.run(cancel).await
    }

    async fn run_lines(
        &self,
        cmd: Cmd,
        cancel: &CancellationToken,
        on_line: OnLine<'_>,
    ) -> Result<CmdOutput, ExportError> {
        cmd.run_lines(cancel, on_line).await
    }
}

/// Runs `cmd` with `runner` from synchronous code, such as
/// [`SystemExporter::detect`](crate::SystemExporter::detect).
pub(crate) fn run_blocking(runner: &dyn CmdRunner, cmd: Cmd) -> Result<CmdOutput, ExportError> {
    block_on(async move { runner.run(cmd, &CancellationToken::new()).await })
}

/// Waits for an async function of this crate, such as
/// [`export_registry`](crate::export_registry), in synchronous code.
///
/// It runs on a current-thread runtime in a separate thread, so this works both inside and
/// outside a Tokio runtime (`detect` is called from `spawn_blocking`).
///
/// It returns as soon as `future` is ready. Work on the blocking pool that `future` has given up
/// is not waited for: a read of a pipe that a descendant of the process keeps open lasts until
/// that one ends, which may be never.
pub fn block_on<T: Send>(
    future: impl Future<Output = Result<T, ExportError>> + Send,
) -> Result<T, ExportError> {
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("sk-system-cmd".to_owned())
            .spawn_scoped(scope, move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                let result = runtime.block_on(future);
                runtime.shutdown_background();
                result
            })?;
        match worker.join() {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

#[cfg(test)]
pub(crate) use fake::FakeCmdRunner;

#[cfg(test)]
mod fake {
    use std::path::Path;
    use std::sync::Mutex;

    use super::*;

    type Handler = Box<dyn Fn(&Cmd) -> Result<CmdOutput, ExportError> + Send + Sync>;

    /// A recorded call: program file name and arguments.
    pub(crate) type Call = (String, Vec<String>);

    /// Fake runner: answers by the program's file name with prepared output; a handler
    /// may also create files (e.g. the export file of `winget export`).
    #[derive(Default)]
    pub(crate) struct FakeCmdRunner {
        handlers: Vec<(String, Handler)>,
        calls: Mutex<Vec<Call>>,
    }

    impl FakeCmdRunner {
        pub(crate) fn new() -> Self {
            Self::default()
        }

        /// Answers calls of the program `name` (file name, case-insensitive) with `handler`.
        pub(crate) fn on(
            mut self,
            name: &str,
            handler: impl Fn(&Cmd) -> Result<CmdOutput, ExportError> + Send + Sync + 'static,
        ) -> Self {
            self.handlers
                .push((name.to_ascii_lowercase(), Box::new(handler)));
            self
        }

        /// Answers calls of `name` with exit code `code` and `stdout`.
        pub(crate) fn output(self, name: &str, code: i32, stdout: &str) -> Self {
            let stdout = stdout.to_owned();
            self.on(name, move |_| {
                Ok(CmdOutput {
                    code,
                    stdout: stdout.clone(),
                    ..CmdOutput::default()
                })
            })
        }

        /// Calls made so far, in order.
        pub(crate) fn calls(&self) -> Vec<Call> {
            self.calls
                .lock()
                .map(|calls| calls.clone())
                .unwrap_or_default()
        }
    }

    #[async_trait]
    impl CmdRunner for FakeCmdRunner {
        async fn run(
            &self,
            cmd: Cmd,
            cancel: &CancellationToken,
        ) -> Result<CmdOutput, ExportError> {
            let name = Path::new(cmd.get_program())
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let args = cmd
                .get_args()
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            if let Ok(mut calls) = self.calls.lock() {
                calls.push((name.clone(), args));
            }
            if cancel.is_cancelled() {
                return Err(ExportError::Cancelled);
            }
            match self.handlers.iter().find(|(n, _)| *n == name) {
                Some((_, handler)) => handler(&cmd),
                None => Err(ExportError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("fake: no handler for {name}"),
                ))),
            }
        }
    }
}
