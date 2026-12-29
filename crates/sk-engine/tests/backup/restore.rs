//! `RestoreJob`: a backup of one computer comes back on another one (SPEC-13 T-13-08).

use std::path::Path;

use async_trait::async_trait;
use sk_backup::ExportRunner;
use sk_core::events::RestorePhase;
use sk_core::win::elevation::{ElevatedOutcome, ElevatedTask};
use sk_engine::{PreparedRestore, RestoreJob};
use sk_restore::{
    ApplySteps, BackupSource, PlanOptions, PlanStatus, RestoreError, RestoreReport, RestoreStatus,
    StepStatus,
};
use sk_system::{ExportError, ExportResult, ExportedFile, RestoreHint};

use super::*;

const FILES: ApplySteps = ApplySteps {
    programs: false,
    files: true,
    registry: false,
    wifi: false,
    drivers: false,
};

/// Starts no program and asks nobody for administrator rights.
fn job(pc: &Pc) -> RestoreJob {
    RestoreJob::new(pc.data(), pc.env.clone())
        .with_registry(Arc::new(MemRegistry::new()))
        .with_elevation(Arc::new(MockBroker::new()))
        .with_processes(Vec::new)
}

/// Exports one driver without a process.
struct OneDriver;

#[async_trait]
impl ExportRunner for OneDriver {
    async fn run(
        &self,
        _: &str,
        _: &serde_json::Value,
        out_dir: &Path,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        fs::write(out_dir.join("a.inf"), "driver")?;
        Ok(ExportResult {
            files: vec![ExportedFile {
                rel_path: "a.inf".into(),
                bytes: 6,
                blake3: blake3::hash(b"driver").to_string(),
            }],
            warnings: vec![],
            restore_hint: RestoreHint::None,
        })
    }

    fn elevated_task(&self, _: &str, _: &Path) -> Option<ElevatedTask> {
        None
    }

    async fn elevated_result(
        &self,
        _: &str,
        _: &Path,
        _: ElevatedOutcome,
        _: &CancellationToken,
    ) -> Result<ExportResult, ExportError> {
        unreachable!("no elevated export")
    }
}

async fn back_up(pc: &Pc, findings: &[Finding]) -> BackupSource {
    let job = pc.job().with_exporters(Arc::new(OneDriver));
    let (result, _) = run(pc, &job, findings, CancellationToken::new()).await;
    BackupSource {
        path: result.unwrap().output_path,
        passphrase: None,
    }
}

async fn plan(job: &RestoreJob, source: BackupSource) -> PreparedRestore {
    let backup = RestoreJob::open(source).await.unwrap();
    job.plan(backup, PlanOptions::default()).await.unwrap()
}

async fn restore(
    job: &RestoreJob,
    prepared: PreparedRestore,
    steps: ApplySteps,
    cancel: CancellationToken,
) -> (Result<RestoreReport, RestoreError>, Vec<Event>) {
    let (events, mut received) = unbounded_channel();
    let result = job.apply(Arc::new(prepared), steps, events, cancel).await;
    let events = std::iter::from_fn(|| received.try_recv().ok()).collect();
    (result, events)
}

#[tokio::test]
async fn a_backup_comes_back_on_another_computer() {
    let old = Pc::new();
    let saved = old.write(r"{DOCUMENTS}\Game\save.dat", b"saved");
    let findings = [old.set(r"{DOCUMENTS}\Game")];
    let source = back_up(&old, &findings).await;

    let new = Pc::new();
    let job = job(&new);
    let prepared = plan(&job, source.clone()).await;
    assert_eq!(prepared.plan.totals.actions.create.files, 1);
    // Planning has changed nothing.
    assert!(!new.path(r"{DOCUMENTS}\Game").exists() && !new.data().exists());

    let (report, events) = restore(&job, prepared, FILES, CancellationToken::new()).await;
    let report = report.unwrap();
    assert_eq!(report.status, RestoreStatus::Finished);
    assert_eq!(report.files.created, 1);
    let restored = new.path(r"{DOCUMENTS}\Game\save.dat");
    assert_eq!(fs::read(&restored).unwrap(), b"saved");
    assert!(new.data().join(&report.journal_path).is_file());
    let phase = RestorePhase::Files;
    assert_eq!(events[0], Event::RestorePhaseStarted { phase });
    let last = events.last().unwrap();
    assert!(
        matches!(
            last,
            Event::BackupProgress {
                files_done: 1,
                files_total: 1,
                ..
            }
        ),
        "{last:?}"
    );

    // Once more on the first computer: the same is there.
    let prepared = plan(&self::job(&old), source).await;
    assert_eq!(prepared.plan.totals.actions.identical.files, 1);
    assert!(saved.is_file());
}

/// FR-13-18, FR-13-14: a new plan of the same job knows what has changed since the first one.
#[tokio::test]
async fn every_plan_looks_at_the_computer_again() {
    let old = Pc::fixture("gamer");
    old.write(r"{STEAM}\userdata\1\config\new.vdf", b"saved");
    let findings = [old.set(r"{STEAM}\userdata\1\config")];
    let source = back_up(&old, &findings).await;

    let new = Pc::new();
    let mut env = new.env.clone();
    let without = plan(&job(&new), source.clone()).await;
    let status = &without.plan.findings[0].status;
    assert!(
        matches!(status, PlanStatus::Unresolved { .. }),
        "{status:?}"
    );
    // The launchers of the environment are used as they are, others are looked for.
    env.launchers = old.env.launchers.clone();
    let job = RestoreJob::new(new.data(), env)
        .with_registry(Arc::new(MemRegistry::new()))
        .with_processes(|| vec!["steam.exe".to_owned()]);
    let with = plan(&job, source).await;
    assert_eq!(with.plan.findings[0].status, PlanStatus::Ready);
    assert_eq!(with.env().running_processes, ["steam.exe"]);
}

#[tokio::test]
async fn a_cancelled_restore_has_a_report() {
    let old = Pc::new();
    old.write(r"{DOCUMENTS}\Game\save.dat", b"saved");
    let findings = [old.set(r"{DOCUMENTS}\Game")];
    let source = back_up(&old, &findings).await;
    let new = Pc::new();
    let job = job(&new);
    let cancel = CancellationToken::new();
    cancel.cancel();

    let backup = RestoreJob::open(source.clone()).await.unwrap();
    let options = PlanOptions {
        cancel: cancel.clone(),
        ..Default::default()
    };
    let result = job.plan(backup, options).await;
    assert!(matches!(result, Err(RestoreError::Cancelled)));

    let prepared = plan(&job, source).await;
    let (report, events) = restore(&job, prepared, FILES, cancel).await;
    let report = report.unwrap();
    assert_eq!(report.status, RestoreStatus::Cancelled);
    assert_eq!(report.files.not_tried, 1);
    assert!(!new.path(r"{DOCUMENTS}\Game").exists());
    assert!(!events.is_empty());
}

/// The drivers wait inside the runtime of the caller, on a blocking thread. Also with one
/// worker thread, and when it is ended right after.
#[test]
fn drivers_go_through_the_broker_of_the_job() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let (report, tasks) = runtime.block_on(async {
        let old = Pc::new();
        let source = back_up(&old, &[export("drivers")]).await;
        let new = Pc::new();
        let outcome = ElevatedOutcome::default();
        let broker = Arc::new(MockBroker::new().with_result(Ok(outcome)));
        let job = job(&new).with_elevation(broker.clone());
        let steps = ApplySteps {
            drivers: true,
            ..Default::default()
        };
        let prepared = plan(&job, source).await;
        let (report, _) = restore(&job, prepared, steps, CancellationToken::new()).await;
        (report.unwrap(), broker.tasks().len())
    });
    runtime.shutdown_background();
    assert_eq!(report.steps.drivers, StepStatus::Done);
    assert_eq!(tasks, 1);
}

#[tokio::test]
async fn a_bad_source_is_an_error_not_a_panic() {
    let pc = Pc::new();
    for name in ["missing.zip", "pc"] {
        let path = pc.root().with_file_name(name);
        let source = BackupSource {
            path,
            passphrase: None,
        };
        assert!(RestoreJob::open(source).await.is_err(), "{name}");
    }
}
