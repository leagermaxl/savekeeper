//! `ExportRunner` over the exporters of `sk-system` (SPEC-10 §4.1, SPEC-06 §4.1).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use sk_backup::ExportRunner;
use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::events::EventSink;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask};
use sk_core::CancellationToken;
use sk_system::{ExportContext, ExportError, ExportResult, SystemExporter};

/// Runs system exporters by id.
pub(super) struct SystemExports {
    exporters: Vec<Arc<dyn SystemExporter>>,
    env: Arc<Environment>,
    config: Arc<Config>,
    events: EventSink,
}

impl SystemExports {
    /// All exporters of the catalogue (SPEC-06 §4.3).
    pub fn new(env: Arc<Environment>, config: Arc<Config>, events: EventSink) -> Self {
        Self {
            exporters: sk_system::registry(),
            env,
            config,
            events,
        }
    }

    fn find(&self, id: &str) -> Option<&Arc<dyn SystemExporter>> {
        self.exporters.iter().find(|e| e.id() == id)
    }
}

#[async_trait]
impl ExportRunner for SystemExports {
    async fn run(
        &self,
        exporter_id: &str,
        params: &serde_json::Value,
        out_dir: &Path,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        // A report of a newer version may have exporters this one does not know.
        let exporter = self.find(exporter_id).ok_or(ExportError::NotAvailable)?;
        let ctx = ExportContext {
            env: &self.env,
            target_dir: out_dir,
            cancel,
            events: &self.events,
            elevated: self.env.is_elevated,
            config: &self.config.system,
        };
        exporter.run(&ctx, params).await
    }

    fn elevated_task(&self, exporter_id: &str, out_dir: &Path) -> Option<ElevatedTask> {
        self.find(exporter_id)?.elevated_task(out_dir)
    }

    async fn elevated_result(
        &self,
        exporter_id: &str,
        out_dir: &Path,
        outcome: ElevatedOutcome,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        let exporter = Arc::clone(self.find(exporter_id).ok_or(ExportError::NotAvailable)?);
        let (out_dir, cancel): (PathBuf, _) = (out_dir.to_owned(), cancel.clone());
        // It hashes every file.
        tokio::task::spawn_blocking(move || exporter.elevated_result(&out_dir, &outcome, &cancel))
            .await
            .map_err(|e| ExportError::Io(std::io::Error::other(e)))?
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use sk_core::model::Finding;
    use sk_system::{Availability, ExportedFile, RestoreHint};
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;

    /// Answers with its input in place of file names.
    struct Echo;

    fn answer(text: String) -> ExportResult {
        ExportResult {
            files: vec![ExportedFile {
                rel_path: text.into(),
                bytes: 0,
                blake3: String::new(),
            }],
            warnings: vec![],
            restore_hint: RestoreHint::None,
        }
    }

    #[async_trait]
    impl SystemExporter for Echo {
        fn id(&self) -> &'static str {
            "echo"
        }
        fn detect(&self, _: &Environment) -> Availability {
            unreachable!("only in a scan")
        }
        fn plan(&self, _: &Environment, _: &Availability) -> Option<Finding> {
            unreachable!("only in a scan")
        }
        async fn run(
            &self,
            ctx: &ExportContext<'_>,
            params: &serde_json::Value,
        ) -> Result<ExportResult, ExportError> {
            Ok(answer(format!(
                "{} {} {} {} {}",
                ctx.target_dir.display(),
                params,
                ctx.elevated,
                ctx.config.winget_timeout_s,
                ctx.cancel.is_cancelled()
            )))
        }
        fn elevated_task(&self, out_dir: &Path) -> Option<ElevatedTask> {
            Some(ElevatedTask::ExportDrivers {
                out_dir: out_dir.to_owned(),
            })
        }
        fn elevated_result(
            &self,
            out_dir: &Path,
            outcome: &ElevatedOutcome,
            _: &CancellationToken,
        ) -> Result<ExportResult, ExportError> {
            let code = outcome.exit_code;
            Ok(answer(format!("{} {code}", out_dir.display())))
        }
    }

    #[tokio::test]
    async fn everything_reaches_the_exporter() {
        let mut env = Environment::fake(Path::new("/pc"));
        env.is_elevated = true;
        let mut config = Config::default();
        config.system.winget_timeout_s = 7;
        let exports = SystemExports {
            exporters: vec![Arc::new(Echo)],
            env: Arc::new(env),
            config: Arc::new(config),
            events: unbounded_channel().0,
        };
        let (out, cancel) = (Path::new("out"), CancellationToken::new());
        cancel.cancel();
        let name = |result: ExportResult| result.files[0].rel_path.display().to_string();

        let params = serde_json::json!({ "a": 1 });
        let result = exports.run("echo", &params, out, &cancel).await.unwrap();
        assert_eq!(name(result), r#"out {"a":1} true 7 true"#);
        let task = ElevatedTask::ExportDrivers {
            out_dir: out.to_owned(),
        };
        assert_eq!(exports.elevated_task("echo", out), Some(task));
        let outcome = ElevatedOutcome {
            exit_code: 5,
            ..ElevatedOutcome::default()
        };
        let result = exports.elevated_result("echo", out, outcome, &cancel).await;
        assert_eq!(name(result.unwrap()), "out 5");

        // An exporter this version does not have.
        assert_eq!(exports.elevated_task("other", out), None);
        let result = exports.run("other", &params, out, &cancel).await;
        assert!(matches!(result, Err(ExportError::NotAvailable)));
    }

    /// Of the real exporters only `drivers` asks for administrator rights.
    #[test]
    fn catalogue() {
        let exports = SystemExports::new(
            Arc::new(Environment::fake(Path::new("/pc"))),
            Arc::new(Config::default()),
            unbounded_channel().0,
        );
        let elevated: Vec<&str> = sk_system::registry()
            .iter()
            .map(|e| e.id())
            .filter(|id| exports.elevated_task(id, Path::new("out")).is_some())
            .collect();
        assert_eq!(elevated, ["drivers"]);
    }
}
