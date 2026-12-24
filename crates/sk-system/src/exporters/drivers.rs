//! The `drivers` exporter (SPEC-06 §4.3): `pnputil /export-driver *` of the third-party
//! driver packages of the driver store, restored with `pnputil /add-driver` (SPEC-13
//! FR-13-12).
//!
//! The export needs administrator rights (FR-06-03) and goes only through the elevation
//! broker of SPEC-14 §4.5, also when this process has the rights already: `pnputil` must
//! not write as administrator into a folder the user can write to. `elevated_task` names
//! the task and `elevated_result` turns its outcome into the export result; `run` is
//! always [`ExportError::NeedsElevation`].

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use sk_core::env::Environment;
use sk_core::model::{Category, Finding, Sensitivity};
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask};
use sk_core::CancellationToken;

use super::{describe_file, failure_text, plan_finding, unavailable, warning, Plan, NOT_WINDOWS};
use crate::cmd::{run_blocking, Cmd, CmdOutput, CmdRunner, SystemCmdRunner};
use crate::error::ExportError;
use crate::exporter::{Availability, ExportContext, ExportResult, RestoreHint, SystemExporter};
use crate::reg_export::windir;

/// Exporter identifier.
pub(crate) const ID: &str = "drivers";

/// Parameter: export only third-party drivers (SPEC-06 §4.3). `pnputil /export-driver *`
/// exports only those (`oem*.inf`), inbox drivers come with Windows.
pub(crate) const ONLY_THIRD_PARTY: &str = "only_third_party";

/// Executable name of the driver store console tool.
pub(crate) const PNPUTIL_EXE: &str = "pnputil.exe";

/// Finding title (i18n key).
const TITLE: &str = "system.title.drivers";

/// Warning: `pnputil` exported drivers but exited with a non-zero code. Args: `code`.
pub(crate) const ISSUE_EXIT_CODE: &str = "issue.system.drivers_export_exit_code";

/// Timeout of `pnputil /enum-drivers` in `detect` (FR-06-01: ≤ 500 ms; it takes about
/// 250 ms with 125 packages). A timeout leaves the size unknown.
const DETECT_TIMEOUT: Duration = Duration::from_millis(500);

/// Size estimate of one exported driver package (SPEC-06 §4.3: ~5 MB).
const ESTIMATE_BYTES_PER_DRIVER: u64 = 5 * 1024 * 1024;

/// Third-party driver packages, exported by an elevated task.
pub(crate) struct DriversExporter {
    runner: Arc<dyn CmdRunner>,
}

impl DriversExporter {
    /// The exporter with real processes.
    pub(crate) fn new() -> Self {
        Self {
            runner: Arc::new(SystemCmdRunner),
        }
    }

    /// The exporter with the given process runner (tests).
    #[cfg(test)]
    pub(crate) fn with_runner(runner: Arc<dyn CmdRunner>) -> Self {
        Self { runner }
    }

    /// `detect` without the platform check: [`Availability::NeedsElevation`], or
    /// Available when the process already has administrator rights. The size is the
    /// number of third-party packages that `pnputil /enum-drivers` lists (500 ms
    /// timeout) × 5 MB; when the listing fails it is unknown.
    pub(crate) fn probe(&self, env: &Environment) -> Availability {
        let packages = self.count_packages(env);
        let estimated_bytes = packages.map(|n| n as u64 * ESTIMATE_BYTES_PER_DRIVER);
        if env.is_elevated {
            let details = packages
                .map(|n| BTreeMap::from([("drivers".to_owned(), n.to_string())]))
                .unwrap_or_default();
            Availability::Available {
                estimated_bytes,
                details,
            }
        } else {
            Availability::NeedsElevation { estimated_bytes }
        }
    }

    /// The number of third-party driver packages, `None` when `pnputil` fails.
    fn count_packages(&self, env: &Environment) -> Option<usize> {
        let program = pnputil_exe(env)?;
        let cmd = Cmd::new(program.to_str()?)
            .args(["/enum-drivers"])
            .timeout(DETECT_TIMEOUT);
        match run_blocking(self.runner.as_ref(), cmd) {
            Ok(output) if output.code == 0 => Some(published_names(&output.stdout).len()),
            Ok(output) => {
                tracing::debug!(code = output.code, "pnputil /enum-drivers failed");
                None
            }
            Err(err) => {
                tracing::debug!(error = %err, "pnputil /enum-drivers did not run");
                None
            }
        }
    }
}

#[async_trait]
impl SystemExporter for DriversExporter {
    fn id(&self) -> &'static str {
        ID
    }

    /// See [`DriversExporter::probe`]; `system.not_windows` outside Windows.
    fn detect(&self, env: &Environment) -> Availability {
        if cfg!(windows) {
            self.probe(env)
        } else {
            unavailable(NOT_WINDOWS)
        }
    }

    fn plan(&self, _env: &Environment, avail: &Availability) -> Option<Finding> {
        let plan = Plan {
            exporter_id: ID,
            title: TITLE,
            category: Category::SystemSettings,
            sensitivity: Sensitivity::None,
            params: default_params(),
        };
        plan_finding(plan, avail)
    }

    /// Always [`ExportError::NeedsElevation`]; nothing is started, whatever the rights of
    /// this process are. The export is [`elevated_task`](Self::elevated_task).
    async fn run(
        &self,
        _ctx: &ExportContext<'_>,
        _params: &serde_json::Value,
    ) -> Result<ExportResult, ExportError> {
        Err(ExportError::NeedsElevation)
    }

    /// `ElevatedTask::ExportDrivers`: `pnputil /export-driver *` into a folder of
    /// administrators, then a copy to `out_dir` with the rights of the user (SPEC-14
    /// §4.5.3).
    fn elevated_task(&self, out_dir: &Path) -> Option<ElevatedTask> {
        Some(ElevatedTask::ExportDrivers {
            out_dir: out_dir.to_path_buf(),
        })
    }

    /// The files the task reports, sorted (one subfolder per package).
    ///
    /// Files with a non-zero exit code are a success with the warning
    /// `issue.system.drivers_export_exit_code`; no file at all is
    /// [`ExportError::ProcessFailed`] for a non-zero exit code and
    /// [`ExportError::NotAvailable`] otherwise. A reported file that is missing or
    /// outside `out_dir` is [`ExportError::Io`].
    fn elevated_result(
        &self,
        out_dir: &Path,
        outcome: &ElevatedOutcome,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        let mut rel_paths = outcome
            .files
            .iter()
            .map(|file| relative_to(out_dir, file))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "an exported file is outside the target folder",
                )
            })?;
        if rel_paths.is_empty() {
            return Err(if outcome.exit_code == 0 {
                ExportError::NotAvailable
            } else {
                let output = CmdOutput {
                    code: outcome.exit_code,
                    stdout: outcome.stdout_tail.clone(),
                    ..CmdOutput::default()
                };
                ExportError::ProcessFailed {
                    code: output.code,
                    stderr: failure_text(&output),
                }
            });
        }
        rel_paths.sort();
        let mut files = Vec::with_capacity(rel_paths.len());
        for rel_path in rel_paths {
            if cancel.is_cancelled() {
                return Err(ExportError::Cancelled);
            }
            files.push(describe_file(out_dir, rel_path)?);
        }
        let mut warnings = Vec::new();
        if outcome.exit_code != 0 {
            let args = BTreeMap::from([("code".to_owned(), outcome.exit_code.to_string())]);
            warnings.push(warning(ISSUE_EXIT_CODE, args));
        }
        Ok(ExportResult {
            files,
            warnings,
            restore_hint: restore_hint(),
        })
    }
}

/// The path of `file` in `out_dir`; `None` if it is not inside. `strip_prefix` alone
/// lets `<out_dir>\..\x` through.
fn relative_to(out_dir: &Path, file: &Path) -> Option<PathBuf> {
    let rel = file.strip_prefix(out_dir).ok()?;
    let mut names = rel.components().peekable();
    let inside = names.peek().is_some() && names.all(|c| matches!(c, Component::Normal(_)));
    inside.then(|| rel.to_path_buf())
}

/// Parameters of a planned finding (SPEC-06 §4.3).
pub(crate) fn default_params() -> serde_json::Value {
    serde_json::json!({ ONLY_THIRD_PARTY: true })
}

/// `pnputil /add-driver *.inf /subdirs /install` in the export folder (SPEC-13
/// FR-13-12, through the elevation helper).
fn restore_hint() -> RestoreHint {
    RestoreHint::Command {
        program: "pnputil".to_owned(),
        args: ["/add-driver", "*.inf", "/subdirs", "/install"]
            .map(str::to_owned)
            .to_vec(),
    }
}

/// `{WINDIR}\System32\pnputil.exe` (SPEC-06 §4.6 item 3: full path, no `PATH` lookup).
fn pnputil_exe(env: &Environment) -> Option<PathBuf> {
    windir(env).map(|dir| dir.join("System32").join(PNPUTIL_EXE))
}

/// The published names (`oem<N>.inf`, lowercase, without duplicates) in the output of
/// `pnputil /enum-drivers`. The labels of the output are localized, so only the
/// `oem<N>.inf` words are taken (NFR-06-02).
pub(crate) fn published_names(output: &str) -> BTreeSet<String> {
    output
        .split(|c: char| c.is_whitespace() || c == ':')
        .filter(|word| is_published_name(word))
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether `word` is `oem<digits>.inf`, any case.
fn is_published_name(word: &str) -> bool {
    let lower = word.to_ascii_lowercase();
    lower
        .strip_prefix("oem")
        .and_then(|rest| rest.strip_suffix(".inf"))
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}
