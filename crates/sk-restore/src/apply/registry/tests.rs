//! The registry here is in memory: nothing is started, and what would be imported is recorded.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use serde_json::json;
use sk_core::events::EventSink;
use sk_core::win::elevation::MockBroker;
use sk_core::CancellationToken;
use tokio::sync::mpsc::unbounded_channel;

use super::super::tests::{data_dir, log, log_after_crash, not_restored, options, Runner};
use super::super::{ApplySteps, RestoreLog, RestoreStatus, StepStatus};
use super::*;
use crate::plan::tests::{id, Pc, ID, OTHER};
use crate::plan::{BlockReason, ConflictStrategy, PlanStatus};
use crate::reg_file::tests::{file, parsed, KEY, SCOPE};
use RestoreErrorCode as Code;

mod changes;
mod failures;
mod undo;

/// What an import does.
#[derive(Clone, Copy)]
enum Mode {
    Works,
    /// Sets one value and ends with an error of this kind.
    Fails(fn() -> ExportError),
    /// Does nothing and ends with an error of this kind.
    Refuses(fn() -> ExportError),
    /// Sets one value, then SaveKeeper ends.
    Crashes,
}

struct FakeReg {
    now: Mutex<RegFile>,
    /// Reading ends with this error.
    unreadable: Option<ErrorKind>,
    /// An import leaves this value out and reports a success.
    dropped: Option<&'static str>,
    mode: Mutex<Mode>,
    imports: Mutex<Vec<RegFile>>,
    /// Called before an import.
    before: Box<dyn Fn(&Path) + Sync + Send>,
}

impl FakeReg {
    /// `lines` are the values in the key of the tests.
    fn new(lines: &str) -> Self {
        Self::with(parsed(lines))
    }

    fn with(now: RegFile) -> Self {
        Self {
            now: Mutex::new(now),
            unreadable: None,
            dropped: None,
            mode: Mutex::new(Mode::Works),
            imports: Mutex::default(),
            before: Box::new(|_| ()),
        }
    }

    fn now(&self) -> RegFile {
        self.now.lock().unwrap().clone()
    }

    fn set(&self, lines: &str) {
        self.now.lock().unwrap().import(&parsed(lines), usize::MAX);
    }

    fn mode(&self, mode: Mode) {
        *self.mode.lock().unwrap() = mode;
    }

    fn imports(&self) -> usize {
        self.imports.lock().unwrap().len()
    }
}

impl RegAccess for FakeReg {
    fn read(&self, like: &RegFile) -> std::io::Result<RegFile> {
        match self.unreadable {
            Some(kind) => Err(kind.into()),
            None => Ok(self.now().only(like)),
        }
    }

    fn import(&self, file: &Path, _: &CancellationToken) -> Result<(), ExportError> {
        (self.before)(file);
        let mut content = RegFile::parse(&fs::read(file).unwrap(), SCOPE).unwrap();
        if let Some(name) = self.dropped {
            content = content.without(name);
        }
        self.imports.lock().unwrap().push(content.clone());
        let mode = *self.mode.lock().unwrap();
        let limit = match mode {
            Mode::Works => usize::MAX,
            Mode::Refuses(_) => 0,
            Mode::Fails(_) | Mode::Crashes => 1,
        };
        if limit > 0 {
            self.now.lock().unwrap().import(&content, limit);
        }
        match mode {
            Mode::Works => Ok(()),
            Mode::Fails(e) | Mode::Refuses(e) => Err(e()),
            Mode::Crashes => panic!("crash"),
        }
    }
}

const STEPS: ApplySteps = ApplySteps {
    programs: false,
    files: false,
    registry: true,
    wifi: false,
    drivers: false,
};

/// A backup with the registry finding `id` that has the file `content`.
fn save(pc: &mut Pc, id: &str, hive: &str, key: &str, content: &[u8]) {
    let path = format!("registry/{id}.reg");
    fs::create_dir_all(pc.backup().join("registry")).unwrap();
    fs::write(pc.backup().join(&path), content).unwrap();
    let finding = pc.finding(id, "{DOCUMENTS}");
    finding["target"] = json!({ "kind": "registry", "hive": hive, "key": key, "recursive": true });
    finding["archive_path"] = json!(path);
    finding["size"] = json!(content.len());
    finding["blake3"] = json!(blake3::hash(content).to_hex().to_string());
}

/// Its only finding, [`ID`], is the key of the tests with the values `lines`.
fn pc(lines: &str) -> Pc {
    pc_with(&file(lines))
}

fn pc_with(content: &[u8]) -> Pc {
    let mut pc = Pc::new();
    pc.manifest["findings"] = json!([]);
    save(&mut pc, ID, "hkcu", KEY, content);
    pc
}

fn restore(pc: &Pc, registry: &FakeReg) -> RestoreReport {
    let backup = pc.open();
    let opts = options(ConflictStrategy::Skip);
    let plan = pc.try_plan(&backup, &opts).unwrap();
    let mut runner = Runner::new(pc);
    runner.registry = registry;
    runner.run_steps(&backup, &plan, STEPS)
}

/// `imported, identical, failed, not_tried`.
fn counts(report: &RestoreReport) -> [u64; 4] {
    let keys = &report.registry;
    [keys.imported, keys.identical, keys.failed, keys.not_tried]
}
