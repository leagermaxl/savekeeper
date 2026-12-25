//! Exporters that start no program.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use async_trait::async_trait;
use sk_backup::ExportRunner;
use sk_core::model::{IssueSeverity, ScanIssue};
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask};
use sk_core::CancellationToken;
use sk_system::{ExportError, ExportResult, ExportedFile, RestoreHint};

pub type OnExport = dyn Fn() + Send + Sync;

/// `ExportRunner` with the exporters `slow`, which waits for the cancellation, `warns` and
/// `drivers`, which needs administrator rights.
pub struct FakeExports {
    pub started: Box<OnExport>,
}

#[async_trait]
impl ExportRunner for FakeExports {
    async fn run(
        &self,
        exporter_id: &str,
        _: &serde_json::Value,
        out_dir: &Path,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        (self.started)();
        if exporter_id == "slow" {
            cancel.cancelled().await;
            return Err(ExportError::Cancelled);
        }
        fs::write(out_dir.join("a.txt"), "exported")?;
        Ok(ExportResult {
            files: vec![ExportedFile {
                rel_path: "a.txt".into(),
                bytes: 8,
                blake3: blake3::hash(b"exported").to_string(),
            }],
            warnings: vec![ScanIssue {
                severity: IssueSeverity::Warning,
                source: "system".to_owned(),
                path: None,
                message_key: "issue.system.test".to_owned(),
                message_args: BTreeMap::from([("name".to_owned(), "HomeNet".to_owned())]),
            }],
            restore_hint: RestoreHint::None,
        })
    }

    fn elevated_task(&self, exporter_id: &str, out_dir: &Path) -> Option<ElevatedTask> {
        (exporter_id == "drivers").then(|| ElevatedTask::ExportDrivers {
            out_dir: out_dir.to_owned(),
        })
    }

    async fn elevated_result(
        &self,
        _: &str,
        _: &Path,
        _: ElevatedOutcome,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        unreachable!("the prompt is declined")
    }
}
