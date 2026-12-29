//! `RestoreJob`: a restore with everything it works with (SPEC-01 §4.4, SPEC-13 §4.1).

use std::path::PathBuf;
use std::sync::Arc;

use sk_backup::RetryPolicy;
use sk_core::env::Environment;
use sk_core::events::{EventSink, ThrottledSink};
use sk_core::fs::FsScanner;
use sk_core::registry::{RegistryReader, SystemRegistry};
use sk_core::win::elevation::ElevationBroker;
use sk_core::win::power::KeepAwake;
use sk_core::CancellationToken;
use sk_restore::{
    ApplySteps, BackupSource, OpenedBackup, PlanOptions, RestoreContext, RestoreError, RestorePlan,
    RestoreReport,
};
use sk_scan::RealFs;
use tokio::runtime::Handle;
use tokio::sync::mpsc::unbounded_channel;

use crate::backup::{broker, enriched};

/// Restores a backup to this computer: [`open`](Self::open), [`plan`](Self::plan),
/// [`apply`](Self::apply), each on a blocking thread.
///
/// All need a Tokio runtime with I/O and time enabled. Dropping a future stops its work, which
/// then ends in the background. A runtime should be ended with `shutdown_background`: a hung
/// drive must not keep the program running.
#[derive(Clone)]
pub struct RestoreJob {
    data_dir: PathBuf,
    env: Environment,
    /// `None`: `RealFs` for the environment.
    scanner: Option<Arc<dyn FsScanner>>,
    /// `None`: `SystemRegistry`.
    registry: Option<Arc<dyn RegistryReader>>,
    /// `None`: a broker for the rights of this process.
    elevation: Option<Arc<dyn ElevationBroker>>,
    processes: fn() -> Vec<String>,
}

/// A plan with what it was made for.
pub struct PreparedRestore {
    /// The caller may change what is `selected` in it.
    pub plan: RestorePlan,
    backup: Arc<OpenedBackup>,
    env: Environment,
}

impl PreparedRestore {
    /// The backup of the plan.
    pub fn backup(&self) -> &Arc<OpenedBackup> {
        &self.backup
    }

    /// The environment of the plan, with the launchers and the installed programs.
    pub fn env(&self) -> &Environment {
        &self.env
    }
}

impl RestoreJob {
    /// `data_dir` is `savekeeper-data`, `env` is this machine ([`Environment::detect`]). If
    /// `env` has launchers or installed programs, they are used as they are: leave them empty,
    /// and every plan looks for them again.
    pub fn new(data_dir: PathBuf, env: Environment) -> Self {
        Self {
            data_dir,
            env,
            scanner: None,
            registry: None,
            elevation: None,
            processes: sk_core::env::running_processes,
        }
    }

    /// Replaces the file system scanner that looks for the launchers.
    #[must_use]
    pub fn with_scanner(mut self, scanner: Arc<dyn FsScanner>) -> Self {
        self.scanner = Some(scanner);
        self
    }

    /// Replaces the registry in which launchers and installed programs are looked for. The keys
    /// of the backup are still compared with the real one and written there.
    #[must_use]
    pub fn with_registry(mut self, registry: Arc<dyn RegistryReader>) -> Self {
        self.registry = Some(registry);
        self
    }

    /// Replaces the elevation broker: `MockBroker` in tests, which must not show a UAC prompt.
    #[must_use]
    pub fn with_elevation(mut self, elevation: Arc<dyn ElevationBroker>) -> Self {
        self.elevation = Some(elevation);
        self
    }

    /// Replaces the list of running processes, which is made anew for every plan and restore.
    #[must_use]
    pub fn with_processes(mut self, processes: fn() -> Vec<String>) -> Self {
        self.processes = processes;
        self
    }

    /// [`sk_restore::open`]. With an encrypted backup it cannot be stopped in the middle.
    pub async fn open(source: BackupSource) -> Result<Arc<OpenedBackup>, RestoreError> {
        blocking(move || sk_restore::open(source).map(Arc::new)).await
    }

    /// [`sk_restore::plan`] for what is on this computer now: after programs were installed, a
    /// new plan finds their folders (FR-13-18). Only reads.
    pub async fn plan(
        &self,
        backup: Arc<OpenedBackup>,
        mut opts: PlanOptions,
    ) -> Result<PreparedRestore, RestoreError> {
        opts.cancel = opts.cancel.child_token();
        let _cancel_on_drop = opts.cancel.clone().drop_guard();
        let job = self.clone();
        blocking(move || {
            let env = job.environment();
            let plan = sk_restore::plan(&backup, &env, &opts)?;
            Ok(PreparedRestore { plan, backup, env })
        })
        .await
    }

    /// Restores `steps` of a plan ([`sk_restore::apply`]), with throttled
    /// `Event::BackupProgress`. The computer does not go to sleep meanwhile.
    ///
    /// Of the programs and Wi-Fi networks, the `selected` ones are restored: ask the user before
    /// `steps.programs` (FR-13-10). `cancel` ends it with a report of what is done.
    pub async fn apply(
        &self,
        restore: Arc<PreparedRestore>,
        steps: ApplySteps,
        events: EventSink,
        cancel: CancellationToken,
    ) -> Result<RestoreReport, RestoreError> {
        let cancel = cancel.child_token();
        let _cancel_on_drop = cancel.clone().drop_guard();
        let (sender, mut received) = unbounded_channel();
        let throttled = ThrottledSink::new(events);
        let job = self.clone();
        let runtime = Handle::current();
        // It works without yielding, but for the drivers.
        let work = blocking(move || {
            let _awake = KeepAwake::new("SaveKeeper is restoring a backup")
                .map_err(|error| tracing::warn!(%error, "the computer may go to sleep"));
            let mut env = restore.env.clone();
            env.running_processes = (job.processes)();
            let elevation = broker(job.elevation.as_ref(), &env, &job.data_dir);
            let context = RestoreContext {
                env: &env,
                data_dir: &job.data_dir,
                elevation: &*elevation,
                retry_locked: RetryPolicy::default(),
                events: sender,
                cancel,
            };
            let apply = sk_restore::apply(&restore.backup, &restore.plan, steps, &context);
            runtime.block_on(apply)
        });
        tokio::pin!(work);
        let result = loop {
            tokio::select! {
                Some(event) = received.recv() => throttled.send(event),
                result = &mut work => break result,
            }
        };
        while let Ok(event) = received.try_recv() {
            throttled.send(event);
        }
        throttled.flush();
        result
    }

    fn environment(&self) -> Environment {
        let scanner = match &self.scanner {
            Some(scanner) => Arc::clone(scanner),
            None => Arc::new(RealFs::new(&self.env)),
        };
        let registry = match &self.registry {
            Some(registry) => Arc::clone(registry),
            None => Arc::new(SystemRegistry),
        };
        let mut env = enriched(&self.env, &*scanner, &registry);
        env.running_processes = (self.processes)();
        env
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, RestoreError> + Send + 'static,
) -> Result<T, RestoreError> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        // The runtime is shutting down.
        Err(_) => Err(RestoreError::Cancelled),
    }
}
