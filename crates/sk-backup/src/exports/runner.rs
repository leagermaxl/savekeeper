//! What the export phase needs from `sk-system` (SPEC-10 §4.1).

use std::path::Path;

use async_trait::async_trait;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask};
use sk_core::CancellationToken;
use sk_system::{ExportError, ExportResult};

/// Runs system exporters by id (SPEC-06), so that the backup is tested without
/// `winget`, `netsh` and other programs.
#[async_trait]
pub trait ExportRunner: Send + Sync {
    /// Runs the export into the existing folder `out_dir` (`SystemExporter::run`).
    ///
    /// Several exports with the same id get the same folder, one after another: a
    /// later one must keep the files of the earlier ones and use other names. The
    /// folders of the exports that ran before are next to `out_dir`, named by id.
    async fn run(
        &self,
        exporter_id: &str,
        params: &serde_json::Value,
        out_dir: &Path,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError>;

    /// The task of the elevation helper that does the export
    /// (`SystemExporter::elevated_task`); `None` for a plain [`run`](Self::run). An
    /// export with a task never goes through `run`.
    fn elevated_task(&self, exporter_id: &str, out_dir: &Path) -> Option<ElevatedTask>;

    /// The result of the export from the outcome of its task
    /// (`SystemExporter::elevated_result`, which blocks, in `spawn_blocking`).
    async fn elevated_result(
        &self,
        exporter_id: &str,
        out_dir: &Path,
        outcome: ElevatedOutcome,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError>;
}
