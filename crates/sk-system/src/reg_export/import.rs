//! Import of a `.reg` file with `reg.exe import` (SPEC-13 §4.4). This is the only code of the
//! crate that writes to the registry; only the restore calls it.

use std::io;
use std::path::Path;
use std::time::Duration;

use sk_core::CancellationToken;

use super::{reg_exe, system_windir, RegExport};
use crate::cmd::Cmd;
use crate::error::ExportError;
use crate::exporters::failure_text;

/// How long a started import may go on after a cancellation: it takes milliseconds, and one that
/// is killed leaves a half of the values.
const GRACE: Duration = Duration::from_secs(5);

/// Imports `file` with `{WINDIR}\System32\reg.exe import "<file>"`.
///
/// **The file is not checked**: it may write to any key and delete keys. The caller has made it
/// and makes sure that nobody changes it meanwhile. `reg.exe` does not open a path of 260
/// characters or more, also with the prefix `\\?\`.
///
/// Errors: [`ExportError::NotAvailable`] when the policy `DisableRegistryTools` is set, and
/// outside Windows; [`ExportError::Io`] when `reg.exe` cannot be started. In both cases nothing
/// was changed. After [`ExportError::ProcessFailed`], [`ExportError::Timeout`] and
/// [`ExportError::Cancelled`] a part of the file may be imported. A cancellation waits up to 5 s
/// for the end of the import.
pub async fn import_registry(file: &Path, cancel: &CancellationToken) -> Result<(), ExportError> {
    let windir = system_windir();
    RegExport::system()
        .import(windir.as_deref(), file, cancel)
        .await
}

impl RegExport {
    /// [`import_registry`] with `reg.exe` from `windir`.
    pub(super) async fn import(
        &self,
        windir: Option<&Path>,
        file: &Path,
        cancel: &CancellationToken,
    ) -> Result<(), ExportError> {
        if cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        if cfg!(not(windows)) && windir.is_none() || self.registry_tools_disabled() {
            return Err(ExportError::NotAvailable);
        }
        let program = windir.map(reg_exe);
        let Some(program) = program.as_deref().and_then(Path::to_str) else {
            let message = "the Windows folder is unknown";
            return Err(io::Error::new(io::ErrorKind::NotFound, message).into());
        };
        let cmd = Cmd::new(program).args(["import".as_ref(), file.as_os_str()]);
        let kill = CancellationToken::new();
        let run = self.runner.run(cmd, &kill);
        tokio::pin!(run);
        let output = tokio::select! {
            output = &mut run => output,
            () = async {
                cancel.cancelled().await;
                tokio::time::sleep(GRACE).await;
            } => {
                kill.cancel();
                run.await
            }
        }?;
        if output.code != 0 {
            return Err(ExportError::ProcessFailed {
                code: output.code,
                stderr: failure_text(&output),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use async_trait::async_trait;
    use sk_core::model::RegHive;
    use sk_core::registry::MemRegistry;

    use super::*;
    use crate::cmd::{CmdOutput, CmdRunner, FakeCmdRunner};
    use crate::reg_export::{DISABLE_REGISTRY_TOOLS, POLICY_SYSTEM_KEY, REG_EXE};

    fn windir() -> PathBuf {
        PathBuf::from(r"C:\Windows")
    }

    /// Nothing is started: the runner only records.
    async fn import(
        runner: FakeCmdRunner,
        registry: MemRegistry,
        windir: Option<&Path>,
        cancel: &CancellationToken,
    ) -> (Result<(), ExportError>, Vec<(String, Vec<String>)>) {
        let runner = Arc::new(runner);
        let export = RegExport::new(runner.clone(), Arc::new(registry));
        let file = Path::new(r"\\?\D:\data\a b.reg");
        let result = export.import(windir, file, cancel).await;
        (result, runner.calls())
    }

    #[tokio::test]
    async fn reg_exe_imports_the_file() {
        let runner = FakeCmdRunner::new().on(REG_EXE, |cmd| {
            let expected = windir().join("System32").join(REG_EXE);
            assert_eq!(cmd.get_program(), expected.as_os_str());
            Ok(CmdOutput::default())
        });
        let cancel = CancellationToken::new();
        let (result, calls) = import(runner, MemRegistry::new(), Some(&windir()), &cancel).await;
        result.unwrap();
        let args = ["import", r"\\?\D:\data\a b.reg"].map(str::to_owned);
        assert_eq!(calls, [(REG_EXE.to_owned(), args.to_vec())]);
    }

    #[tokio::test]
    async fn errors_are_told_apart() {
        let cancel = CancellationToken::new();
        let runner = || FakeCmdRunner::new().output(REG_EXE, 1, "no");
        let (result, _) = import(runner(), MemRegistry::new(), Some(&windir()), &cancel).await;
        assert!(matches!(
            result,
            Err(ExportError::ProcessFailed { code: 1, .. })
        ));

        let mut policy = MemRegistry::new();
        policy.set_dword(RegHive::Hklm, POLICY_SYSTEM_KEY, DISABLE_REGISTRY_TOOLS, 1);
        let (result, calls) = import(runner(), policy, Some(&windir()), &cancel).await;
        assert!(matches!(result, Err(ExportError::NotAvailable)));
        assert_eq!(calls, []);

        // No reg.exe.
        let none = FakeCmdRunner::new();
        let (result, _) = import(none, MemRegistry::new(), Some(&windir()), &cancel).await;
        assert!(matches!(result, Err(ExportError::Io(_))));

        cancel.cancel();
        let (result, calls) = import(runner(), MemRegistry::new(), Some(&windir()), &cancel).await;
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert_eq!(calls, []);
    }

    /// Runs until it is killed, or for a second.
    struct Slow {
        hangs: bool,
        cancel: CancellationToken,
    }

    #[async_trait]
    impl CmdRunner for Slow {
        async fn run(&self, _: Cmd, kill: &CancellationToken) -> Result<CmdOutput, ExportError> {
            self.cancel.cancel();
            if self.hangs {
                kill.cancelled().await;
                return Err(ExportError::Cancelled);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
            Ok(CmdOutput::default())
        }
    }

    #[tokio::test]
    async fn a_started_import_may_end() {
        for hangs in [false, true] {
            let cancel = CancellationToken::new();
            let runner = Slow {
                hangs,
                cancel: cancel.clone(),
            };
            let export = RegExport::new(Arc::new(runner), Arc::new(MemRegistry::new()));
            let result = export
                .import(Some(&windir()), Path::new("a.reg"), &cancel)
                .await;
            match hangs {
                false => result.unwrap(),
                true => assert!(matches!(result, Err(ExportError::Cancelled))),
            }
        }
    }
}
