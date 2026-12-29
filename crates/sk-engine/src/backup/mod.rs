//! `BackupJob`: a backup with everything it works with (SPEC-01 §4.4, SPEC-10 §4.1).

mod exports;

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_backup::{
    run_backup, stale_partials, BackupContext, BackupError, BackupEstimate, BackupFormat,
    BackupOptions, BackupRequest, BackupResult, BackupTarget, EstimateWarning, ExportRunner,
    Passphrase, RetryPolicy,
};
use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::events::{Event, EventSink, ThrottledSink};
use sk_core::fs::FsScanner;
use sk_core::model::{FindingId, IssueSeverity, ScanReport};
use sk_core::privacy::redact;
use sk_core::registry::{RegistryReader, SystemRegistry};
use sk_core::win::elevation::{AlreadyElevatedBroker, ElevationBroker, ShellRunasBroker};
use sk_core::CancellationToken;
use sk_scan::{ExcludeSet, RealFs};
use tokio::runtime::Handle;
use tokio::sync::mpsc::unbounded_channel;

use crate::pipeline::issue;
use exports::SystemExports;

/// Largest zip compression level.
const MAX_LEVEL: u8 = 9;

/// Backs up selected findings of a scan report.
///
/// [`run`](Self::run) makes a whole backup. To offer a retry of the locked files, call
/// [`sk_backup::begin`], [`sk_backup::retry_locked`] and [`sk_backup::finalize`] with
/// [`request`](Self::request) and [`context`](Self::context) instead.
#[derive(Clone)]
pub struct BackupJob {
    config: Arc<Config>,
    data_dir: PathBuf,
    env: Environment,
    format: Option<BackupFormat>,
    passphrase: Option<Passphrase>,
    app_version: String,
    /// `None`: `RealFs` for the environment.
    scanner: Option<Arc<dyn FsScanner>>,
    /// `None`: `SystemRegistry`.
    registry: Option<Arc<dyn RegistryReader>>,
    /// `None`: the exporters of `sk-system`.
    exporters: Option<Arc<dyn ExportRunner>>,
    /// `None`: a broker for the rights of this process.
    elevation: Option<Arc<dyn ElevationBroker>>,
}

impl BackupJob {
    /// A job with the options of `config.backup`. `data_dir` is `savekeeper-data`
    /// ([`DataDir::root`](sk_core::config::DataDir)), `env` is this machine
    /// ([`Environment::detect`]).
    pub fn new(config: Arc<Config>, data_dir: PathBuf, env: Environment) -> Self {
        Self {
            config,
            data_dir,
            env,
            format: None,
            passphrase: None,
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            scanner: None,
            registry: None,
            exporters: None,
            elevation: None,
        }
    }

    /// Writes this format instead of `config.backup.format`.
    #[must_use]
    pub fn with_format(mut self, format: BackupFormat) -> Self {
        self.format = Some(format);
        self
    }

    /// Encrypts the backup, whatever `config.backup.encrypt` is.
    #[must_use]
    pub fn with_passphrase(mut self, passphrase: Passphrase) -> Self {
        self.passphrase = Some(passphrase);
        self
    }

    /// Version written to `manifest.json`.
    #[must_use]
    pub fn with_app_version(mut self, version: String) -> Self {
        self.app_version = version;
        self
    }

    /// Replaces the file system scanner.
    #[must_use]
    pub fn with_scanner(mut self, scanner: Arc<dyn FsScanner>) -> Self {
        self.scanner = Some(scanner);
        self
    }

    /// Replaces the registry (`MemRegistry` in tests). `reg.exe`, which exports whole
    /// branches, still reads the real one.
    #[must_use]
    pub fn with_registry(mut self, registry: Arc<dyn RegistryReader>) -> Self {
        self.registry = Some(registry);
        self
    }

    /// Replaces the system exporters.
    #[must_use]
    pub fn with_exporters(mut self, exporters: Arc<dyn ExportRunner>) -> Self {
        self.exporters = Some(exporters);
        self
    }

    /// Replaces the elevation broker: `MockBroker` in tests, which must not show a UAC
    /// prompt.
    #[must_use]
    pub fn with_elevation(mut self, elevation: Arc<dyn ElevationBroker>) -> Self {
        self.elevation = Some(elevation);
        self
    }

    /// The request for a backup of `selection` with the options of this job.
    ///
    /// If `config.backup.encrypt` is on and there is no passphrase, the request has an
    /// empty one: such a backup is refused ([`BackupError::PassphraseTooShort`]) instead of
    /// being written without encryption.
    pub fn request(
        &self,
        report: Arc<ScanReport>,
        selection: BTreeSet<FindingId>,
        target: BackupTarget,
    ) -> BackupRequest {
        let config = &self.config.backup;
        let missing = || config.encrypt.then(|| Passphrase::from(String::new()));
        BackupRequest {
            report,
            selection,
            target,
            options: BackupOptions {
                format: self.format.unwrap_or(config.format),
                compression_level: config.compression_level.min(MAX_LEVEL),
                encryption: self.passphrase.clone().or_else(missing),
                verify: config.verify,
                keep_partial_on_cancel: false,
                retry_locked: RetryPolicy::default(),
            },
        }
    }

    /// [`sk_backup::estimate`] with two more kinds of warnings (SPEC-10 §4.6): the temporary
    /// folders that a crashed backup left in the data folder (`StalePartial`), and, at the
    /// end, exclusions that are not those of the scan (`ExclusionsChanged`).
    pub fn estimate(&self, request: &BackupRequest) -> Result<BackupEstimate, BackupError> {
        let mut estimate = sk_backup::estimate(request)?;
        for stale in stale_partials(&self.data_dir) {
            // The data folder may be the target.
            let is_known = estimate.warnings.iter().any(
                |w| matches!(w, EstimateWarning::StalePartial { path, .. } if *path == stale.path),
            );
            if !is_known {
                estimate.warnings.push(stale.into());
            }
        }
        // Reports of older versions do not say which exclusions the scan used.
        let scanned = request.report.options.exclude_digest.as_ref();
        if scanned.is_some_and(|digest| *digest != self.config.scan.exclude_digest()) {
            estimate.warnings.push(EstimateWarning::ExclusionsChanged);
        }
        Ok(estimate)
    }

    /// Everything the functions of `sk-backup` need. The progress in `events` is not
    /// throttled.
    ///
    /// Blocking: it looks for the game launchers and the installed programs of this
    /// machine, unless the environment has them.
    pub fn context(&self, events: EventSink, cancel: CancellationToken) -> BackupContext {
        let scanner = match &self.scanner {
            Some(scanner) => Arc::clone(scanner),
            None => Arc::new(RealFs::new(&self.env)),
        };
        let registry = match &self.registry {
            Some(registry) => Arc::clone(registry),
            None => Arc::new(SystemRegistry),
        };
        let env = Arc::new(enriched(&self.env, &*scanner, &registry));
        let exporters = match &self.exporters {
            Some(exporters) => Arc::clone(exporters),
            None => Arc::new(SystemExports::new(
                Arc::clone(&env),
                Arc::clone(&self.config),
                events.clone(),
            )),
        };
        let elevation = broker(self.elevation.as_ref(), &env, &self.data_dir);
        let excludes = self.excludes(&env, &events);
        BackupContext {
            scanner,
            excludes_names_only: Arc::new(excludes.names_only()),
            excludes: Arc::new(excludes),
            registry,
            exporters,
            elevation,
            data_dir: self.data_dir.clone(),
            app_version: self.app_version.clone(),
            ui_language: self.config.ui.language,
            env,
            events,
            cancel,
        }
    }

    /// The exclusions of the `Measure` phase (SPEC-01 §4.4), with its warning about globs
    /// that do not parse.
    fn excludes(&self, env: &Environment, events: &EventSink) -> ExcludeSet {
        ExcludeSet::with_user(env, &self.config.scan.exclude_globs).unwrap_or_else(|error| {
            let error = redact(&error.to_string(), env);
            let mut issue = issue("engine", "issue.scan.bad_exclude_globs", &error);
            issue.severity = IssueSeverity::Warning;
            // Nobody listening is not an error.
            let _ = events.send(Event::Issue { issue });
            ExcludeSet::builtin(env)
        })
    }

    /// Makes a whole backup (`sk_backup::run_backup`) on a blocking thread, with throttled
    /// `Event::BackupProgress` (FR-10-13). It checks [`estimate`](Self::estimate) itself.
    ///
    /// Needs a Tokio runtime with I/O and time enabled. Dropping the future cancels the
    /// backup, which then ends in the background. A runtime should be ended with
    /// `shutdown_background`: a hung helper process must not keep the program running.
    pub async fn run(
        &self,
        report: Arc<ScanReport>,
        selection: BTreeSet<FindingId>,
        target: BackupTarget,
        events: EventSink,
        cancel: CancellationToken,
    ) -> Result<BackupResult, BackupError> {
        for stale in stale_partials(&self.data_dir) {
            tracing::warn!(path = %stale.path.display(), "an interrupted backup left temporary files");
        }
        let request = self.request(report, selection, target);
        let cancel = cancel.child_token();
        let _cancel_on_drop = cancel.clone().drop_guard();
        let (sender, mut received) = unbounded_channel();
        let throttled = ThrottledSink::new(events);
        let job = self.clone();
        let runtime = Handle::current();
        // The backup copies files without yielding.
        let mut work = tokio::task::spawn_blocking(move || {
            let context = job.context(sender, cancel);
            runtime.block_on(run_backup(request, &context))
        });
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
        match result {
            Ok(result) => result,
            Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
            // The runtime is shutting down.
            Err(_) => Err(BackupError::Cancelled { partial: None }),
        }
    }
}

/// `replaced`, or the broker for the rights of this process.
pub(crate) fn broker(
    replaced: Option<&Arc<dyn ElevationBroker>>,
    env: &Environment,
    data_dir: &Path,
) -> Arc<dyn ElevationBroker> {
    match replaced {
        Some(elevation) => Arc::clone(elevation),
        None if env.is_elevated => Arc::new(AlreadyElevatedBroker),
        None => Arc::new(ShellRunasBroker::new(data_dir)),
    }
}

/// `env` with what the `Environment` phase of a scan adds to it: launchers for the path
/// templates, installed programs for the exports `programs` and `checklist`.
pub(crate) fn enriched(
    env: &Environment,
    scanner: &dyn FsScanner,
    registry: &Arc<dyn RegistryReader>,
) -> Environment {
    let enrich = || {
        let mut env = env.clone();
        if env.launchers.is_empty() {
            for issue in sk_games::enrich_with_registry(&mut env, scanner, Arc::clone(registry)) {
                // The scan has reported it.
                tracing::debug!(key = %issue.message_key, "launcher detection");
            }
        }
        if env.installed_programs.is_empty() {
            sk_system::enrich_with_registry(&mut env, &**registry);
        }
        env
    };
    // As in a scan, a detector that panics costs only its results.
    catch_unwind(AssertUnwindSafe(enrich)).unwrap_or_else(|_| {
        tracing::error!("the detection of launchers and programs panicked");
        env.clone()
    })
}
