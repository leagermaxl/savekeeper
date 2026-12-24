//! Fakes and helpers of the export phase tests. No process is started.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::{json, Value};
use sk_core::config::SystemConfig;
use sk_core::events::Event;
use sk_core::model::{Category, IssueSeverity, Sensitivity};
use sk_core::win::elevation::{ElevatedOutcome, MockBroker};
use sk_system::{ExportContext, ExportedFile, RestoreHint};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::*;
use crate::sink::DirSink;
use crate::{ExportFile, FindingStatus};

type Behaviour = dyn Fn(&str, &Value, &Path) -> Result<ExportResult, ExportError> + Send + Sync;

/// A call of [`FakeExports::run`]: exporter, params, folder.
pub(super) type Call = (String, Value, PathBuf);

/// Runs `behaviour` for every export; the ids in `elevated` have an elevated task,
/// the ids in `real` run the exporter of `sk-system`.
pub(super) struct FakeExports {
    behaviour: Box<Behaviour>,
    elevated: &'static [&'static str],
    real: &'static [&'static str],
    pub calls: Mutex<Vec<Call>>,
}

impl FakeExports {
    pub fn new(
        behaviour: impl Fn(&str, &Value, &Path) -> Result<ExportResult, ExportError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        Self {
            behaviour: Box::new(behaviour),
            elevated: &[],
            real: &[],
            calls: Mutex::default(),
        }
    }

    /// Every export writes `<id>.txt` with its id.
    pub fn writing() -> Self {
        Self::new(|id, _, out| Ok(write(out, &[(&format!("{id}.txt"), id)])))
    }

    pub fn elevated(mut self, ids: &'static [&'static str]) -> Self {
        self.elevated = ids;
        self
    }

    pub fn real(mut self, ids: &'static [&'static str]) -> Self {
        self.real = ids;
        self
    }

    pub fn ids(&self) -> Vec<String> {
        let calls = self.calls.lock().unwrap();
        calls.iter().map(|(id, _, _)| id.clone()).collect()
    }
}

#[async_trait]
impl ExportRunner for FakeExports {
    async fn run(
        &self,
        exporter_id: &str,
        params: &Value,
        out_dir: &Path,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        assert!(!self.elevated.contains(&exporter_id), "needs the broker");
        assert!(out_dir.is_dir());
        let call = (exporter_id.to_owned(), params.clone(), out_dir.to_owned());
        self.calls.lock().unwrap().push(call);
        if !self.real.contains(&exporter_id) {
            return (self.behaviour)(exporter_id, params, out_dir);
        }
        let ctx = ExportContext {
            env: &Environment::fake(Path::new("/fake")),
            target_dir: out_dir,
            cancel,
            events: &unbounded_channel().0,
            elevated: false,
            config: &SystemConfig::default(),
        };
        let exporter = sk_system::exporter(exporter_id).unwrap();
        exporter.run(&ctx, params).await
    }

    fn elevated_task(&self, exporter_id: &str, out_dir: &Path) -> Option<ElevatedTask> {
        self.elevated
            .contains(&exporter_id)
            .then(|| ElevatedTask::ExportDrivers {
                out_dir: out_dir.to_owned(),
            })
    }

    async fn elevated_result(
        &self,
        exporter_id: &str,
        out_dir: &Path,
        outcome: ElevatedOutcome,
        cancel: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        let exporter = sk_system::exporter(exporter_id).unwrap();
        exporter.elevated_result(out_dir, &outcome, cancel)
    }
}

/// [`MockBroker`] that writes files into the folder of the task first.
pub(super) struct WritingBroker {
    pub files: &'static [(&'static str, &'static str)],
    pub exit_code: i32,
    pub mock: MockBroker,
}

#[async_trait]
impl ElevationBroker for WritingBroker {
    async fn run(
        &self,
        task: ElevatedTask,
        events: EventSink,
        cancel: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError> {
        let ElevatedTask::ExportDrivers { out_dir } = &task else {
            panic!("unexpected task");
        };
        assert!(staging::is_empty(out_dir).unwrap());
        let written = write(out_dir, self.files).files;
        let files = written.iter().map(|f| out_dir.join(&f.rel_path)).collect();
        // Records the task; it has no prepared result.
        let _ = self.mock.run(task, events, cancel).await;
        Ok(ElevatedOutcome {
            exit_code: self.exit_code,
            stdout_tail: String::new(),
            files,
        })
    }
}

/// Writes `files` (path with `/`, content) into `out` and reports them, with a size
/// and a hash that are not true.
pub(super) fn write(out: &Path, files: &[(&str, &str)]) -> ExportResult {
    for (rel, content) in files {
        let path = out.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // `\\?\` lets Windows create names such as `aux.txt`.
        fs::write(to_extended(&path), content).unwrap();
    }
    reported(&files.iter().map(|(rel, _)| *rel).collect::<Vec<_>>())
}

/// A result with `files` that nobody wrote.
pub(super) fn reported(files: &[&str]) -> ExportResult {
    ExportResult {
        files: files
            .iter()
            .map(|rel| ExportedFile {
                rel_path: rel.split('/').collect(),
                bytes: 999,
                blake3: "not the hash".to_owned(),
            })
            .collect(),
        warnings: vec![],
        restore_hint: RestoreHint::None,
    }
}

pub(super) fn issue(key: &str, args: &[(&str, &str)]) -> ScanIssue {
    ScanIssue {
        severity: IssueSeverity::Warning,
        source: "system".to_owned(),
        path: None,
        message_key: key.to_owned(),
        message_args: args
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    }
}

/// Folders of a run under `<workspace>/target/tmp`, removed on drop.
pub(super) struct World {
    dir: TempDir,
    pub env: Environment,
    pub cancel: CancellationToken,
}

pub(super) struct Outcome {
    pub result: Result<(), FilesError>,
    pub state: FilesState,
    pub events: UnboundedReceiver<Event>,
}

impl World {
    pub fn new() -> Self {
        let base =
            std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"))
                .unwrap();
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("sk-backup-exports-")
            .tempdir_in(&base)
            .unwrap();
        fs::create_dir(dir.path().join("tmp")).unwrap();
        Self {
            env: Environment::fake(&dir.path().join("pc")),
            dir,
            cancel: CancellationToken::new(),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    pub fn temp(&self) -> PathBuf {
        staging::real_path(&self.dir.path().join("tmp")).unwrap()
    }

    pub fn temp_is_empty(&self) -> bool {
        staging::is_empty(&self.temp()).unwrap()
    }

    /// Runs the phase for all `findings` into a new folder.
    pub async fn run(
        &self,
        exporters: &FakeExports,
        elevation: &dyn ElevationBroker,
        findings: &[Finding],
    ) -> Outcome {
        let mut sink = DirSink::create(&self.out()).unwrap();
        self.run_into(&mut sink, &self.temp(), exporters, elevation, findings)
            .await
    }

    pub async fn run_into(
        &self,
        sink: &mut dyn ArchiveSink,
        temp_dir: &Path,
        exporters: &FakeExports,
        elevation: &dyn ElevationBroker,
        findings: &[Finding],
    ) -> Outcome {
        // The future must be `Send`: the engine spawns the backup.
        fn send<F: std::future::Future + Send>(future: F) -> F {
            future
        }
        let selection = findings.iter().map(|f| f.id.clone()).collect();
        let (tx, events) = unbounded_channel();
        let mut progress = Progress::new(tx.clone(), 0, 0);
        let mut state = FilesState::default();
        let mut phase = ExportPhase {
            env: &self.env,
            exporters,
            elevation,
            temp_dir,
            retry: &RetryPolicy {
                attempts: 1,
                delays_ms: vec![1],
            },
            events: &tx,
            cancel: &self.cancel,
            sink,
            progress: &mut progress,
            state: &mut state,
        };
        let result = send(phase.run(findings, &selection)).await;
        Outcome {
            result,
            state,
            events,
        }
    }

    /// A file of the backup; the path has `/`.
    pub fn saved(&self, path: &str) -> String {
        fs::read_to_string(self.out().join(path)).unwrap()
    }
}

pub(super) fn export(exporter_id: &str) -> Finding {
    export_with(exporter_id, json!({}))
}

pub(super) fn export_with(exporter_id: &str, params: Value) -> Finding {
    finding(
        Target::SystemExport {
            exporter_id: exporter_id.to_owned(),
            params,
        },
        Category::SystemSettings,
    )
}

pub(super) fn finding(target: Target, category: Category) -> Finding {
    Finding {
        id: FindingId::for_target(&target),
        target,
        category,
        app: None,
        title: "test".to_owned(),
        evidence: vec![],
        stats: None,
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: true,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

/// A broker that must not be asked.
pub(super) fn no_broker() -> Arc<MockBroker> {
    Arc::new(MockBroker::new())
}

pub(super) fn saved(path: &str, content: &str) -> ExportFile {
    ExportFile {
        archive_path: path.to_owned(),
        original_name: None,
        size: content.len() as u64,
        blake3: blake3::hash(content.as_bytes()).to_hex().to_string(),
    }
}

pub(super) fn status(out: &Outcome, finding: &Finding) -> FindingStatus {
    out.state.findings[&finding.id].status()
}

pub(super) fn codes(out: &Outcome) -> Vec<ErrorCode> {
    out.state.errors.iter().map(|e| e.code).collect()
}

pub(super) fn nested_result(out: &Path) -> ExportResult {
    write(out, &[("a.txt", "one"), ("sub/b.txt", "second")])
}
