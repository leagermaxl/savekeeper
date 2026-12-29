//! Fakes and helpers of the registry phase tests.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::sync::Mutex;

use sk_core::events::Event;
use sk_core::model::{Category, Sensitivity};
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::*;
use crate::sink::DirSink;

type Behaviour = dyn Fn(&Path) -> Result<(), ExportError> + Send + Sync;

/// Stands for `reg.exe`: runs `behaviour` with the output file.
pub(super) struct FakeBranches {
    behaviour: Box<Behaviour>,
    /// The files have everything.
    pub is_whole: bool,
    pub calls: Mutex<Vec<String>>,
}

impl FakeBranches {
    pub fn new(
        behaviour: impl Fn(&Path) -> Result<(), ExportError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            behaviour: Box::new(behaviour),
            is_whole: true,
            calls: Mutex::default(),
        }
    }

    pub fn writing(content: &'static [u8]) -> Self {
        Self::new(move |out| Ok(fs::write(out, content)?))
    }
}

#[async_trait]
impl BranchExporter for FakeBranches {
    async fn export(
        &self,
        hive: RegHive,
        key: &str,
        out_file: &Path,
        _: &CancellationToken,
    ) -> Result<bool, ExportError> {
        self.calls.lock().unwrap().push(display(hive, key));
        (self.behaviour)(out_file).map(|()| self.is_whole)
    }
}

/// Folders of a run under `<workspace>/target/tmp`, removed on drop.
pub(super) struct World {
    dir: TempDir,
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
            .prefix("sk-backup-registry-")
            .tempdir_in(&base)
            .unwrap();
        fs::create_dir(dir.path().join("tmp")).unwrap();
        Self {
            dir,
            cancel: CancellationToken::new(),
        }
    }

    pub fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    pub fn temp(&self) -> PathBuf {
        self.dir.path().join("tmp")
    }

    pub fn temp_files(&self) -> usize {
        fs::read_dir(self.temp()).unwrap().count()
    }

    pub async fn run(
        &self,
        registry: &dyn RegistryReader,
        branches: &dyn BranchExporter,
        findings: &[Finding],
    ) -> Outcome {
        let mut sink = DirSink::create(&self.out()).unwrap();
        self.run_into(&mut sink, registry, branches, findings).await
    }

    pub async fn run_into(
        &self,
        sink: &mut dyn ArchiveSink,
        registry: &dyn RegistryReader,
        branches: &dyn BranchExporter,
        findings: &[Finding],
    ) -> Outcome {
        let selection = findings.iter().map(|f| f.id.clone()).collect();
        let (tx, events) = unbounded_channel();
        let mut progress = Progress::new(tx, 0, 0);
        let mut state = FilesState::default();
        let result = RegistryPhase {
            registry,
            branches,
            temp_dir: &self.temp(),
            cancel: &self.cancel,
            sink,
            progress: &mut progress,
            state: &mut state,
        }
        .run(findings, &selection)
        .await;
        Outcome {
            result,
            state,
            events,
        }
    }

    /// The saved `.reg` file of `finding`.
    pub fn saved(&self, finding: &Finding) -> Vec<u8> {
        fs::read(self.out().join(registry_path(&finding.id))).unwrap()
    }
}

pub(super) fn finding(key: &str, recursive: bool) -> Finding {
    let target = Target::Registry {
        hive: RegHive::Hkcu,
        key: key.to_owned(),
        recursive,
    };
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::AppConfig,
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

/// Text of a `.reg` file: UTF-16LE with BOM.
pub(super) fn reg_text(bytes: &[u8]) -> String {
    assert_eq!(&bytes[..2], [0xFF, 0xFE], "no UTF-16LE BOM");
    let units: Vec<u16> = bytes[2..]
        .chunks(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    String::from_utf16(&units).unwrap()
}
