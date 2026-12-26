//! The scan pipeline (SPEC-01 §4.4).

mod awake;
mod builtin;
mod classify;
mod confirm;
mod environment;
mod evaluate;
mod games;
mod heuristics;
mod options;
mod preview;
mod run;
mod score;
mod system;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use sk_core::collector::{
    CollectContext, CollectOutput, Collector, PostCollector, PriorResults, ScanScope,
};
use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::error::{CollectorError, EngineError};
use sk_core::events::{Event, EventSink, ScanPhase};
use sk_core::fs::FsScanner;
use sk_core::model::{
    CollectorToggles, EnvironmentSnapshot, Finding, FolderSummary, IssueSeverity, ScanIssue,
    ScanOptionsSnapshot, ScanReport, Totals,
};
use sk_core::path::PathSet;
use sk_core::privacy::redact;
use sk_core::registry::RegistryReader;
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;
use sk_games::GamesCollector;
use sk_scan::{measure_all, ExcludeSet, MeasureOptions};
use time::OffsetDateTime;
use tokio::task::{JoinError, JoinSet};
use uuid::Uuid;

use crate::reports;
use crate::rules::BuiltinRules;
use classify::{BuiltinLlm, CloudQuestion};
pub use confirm::CloudConfirmation;
use games::BuiltinGames;
pub use options::ScanOptions;
pub use preview::preview_items;
use run::Run;
use system::BuiltinSystem;

/// Runs collectors through the phases and builds a [`ScanReport`].
pub struct ScanPipeline {
    config: Arc<Config>,
    collectors: Vec<Arc<dyn Collector>>,
    /// The built-in `heuristics` post-collector; `None` once replaced.
    heuristics: Option<Arc<dyn PostCollector>>,
    post_collectors: Vec<Arc<dyn PostCollector>>,
    /// `None`: `RealFs` for the environment of each run.
    scanner: Option<Arc<dyn FsScanner>>,
    environment: Option<Environment>,
    scans_dir: Option<PathBuf>,
    /// The `rules` collector, loaded anew for each run.
    rules: BuiltinRules,
    /// The `games` collector, built for each run (`with_data_dir`).
    games: BuiltinGames,
    /// Registry of the launcher detectors and of the games collector;
    /// `None`: `SystemRegistry`.
    games_registry: Option<Arc<dyn RegistryReader>>,
    /// The `system` collector and the registry of the installed programs.
    system: BuiltinSystem,
    /// The classifier of the `Classify` phase (SPEC-08 T-08-12).
    llm: BuiltinLlm,
    /// Keeps the computer awake during [`Self::run`].
    keep_awake: awake::Request,
    app_version: String,
}

impl ScanPipeline {
    /// A pipeline with the built-in collectors for `config`: `rules`
    /// (SPEC-04), with the built-in rules only until [`Self::with_rules_dir`],
    /// `system` (SPEC-06), `games` (SPEC-05) once [`Self::with_data_dir`]
    /// is called, and the `heuristics` post-collector (SPEC-07).
    pub fn new(config: Arc<Config>) -> Self {
        Self {
            heuristics: heuristics::builtin(&config),
            config,
            collectors: Vec::new(),
            post_collectors: Vec::new(),
            scanner: None,
            environment: None,
            scans_dir: None,
            rules: BuiltinRules::default(),
            games: BuiltinGames::default(),
            games_registry: None,
            system: BuiltinSystem::default(),
            llm: BuiltinLlm::default(),
            keep_awake: awake::system(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }

    /// Replaces the file system scanner.
    pub fn with_scanner(mut self, scanner: Arc<dyn FsScanner>) -> Self {
        self.scanner = Some(scanner);
        self
    }

    /// Uses `env` instead of `Environment::detect()`.
    pub fn with_environment(mut self, env: Environment) -> Self {
        self.environment = Some(env);
        self
    }

    /// Saves reports to `dir` (`DataDir::scans`).
    pub fn with_scans_dir(mut self, dir: PathBuf) -> Self {
        self.scans_dir = Some(dir);
        self
    }

    /// Loads the user rules from `dir` (`DataDir::rules`) at the start of
    /// each run, besides the built-in ones.
    pub fn with_rules_dir(mut self, dir: PathBuf) -> Self {
        self.rules.dir = Some(dir);
        self
    }

    /// Replaces the registry the rules probe (`MemRegistry` in tests).
    pub fn with_rules_registry(mut self, registry: Arc<dyn RegistryReader>) -> Self {
        self.rules.registry = Some(registry);
        self
    }

    /// Version written to reports.
    pub fn with_app_version(mut self, version: String) -> Self {
        self.app_version = version;
        self
    }

    /// Runs a scan. Cancelling `cancel` stops it with [`EngineError::Cancelled`].
    pub async fn run(
        &self,
        opts: ScanOptions,
        events: EventSink,
        cancel: CancellationToken,
    ) -> Result<ScanReport, EngineError> {
        let started_at = OffsetDateTime::now_utc();
        let run = Run {
            events: &events,
            cancel: &cancel,
            awake: awake::Awake::new(&self.keep_awake),
        };

        let mut acc = Accumulated::default();
        let collect_cancel = cancel.child_token();
        let (env, scanner, games) = run
            .phase(
                ScanPhase::Environment,
                self.environment(&opts.collectors, &collect_cancel, &mut acc, &run),
            )
            .await??;
        let ctx = CollectContext {
            env: Arc::new(env),
            config: Arc::clone(&self.config),
            scanner,
            events: events.clone(),
            cancel: collect_cancel,
            scope: ScanScope {
                drives: opts.drives.clone(),
                roots: opts.roots.clone(),
            },
        };

        let collected = run
            .phase(
                ScanPhase::Collect,
                self.collect(&ctx, &opts.collectors, games),
            )
            .await?;
        acc.extend(collected, &run);
        let post = run
            .phase(
                ScanPhase::Heuristics,
                self.post_collect(&ctx, &opts.collectors, &acc),
            )
            .await?;
        acc.extend(post, &run);

        // The depth of this scan, also recorded in the report (SPEC-01 §4.4).
        let max_depth = opts.max_depth.unwrap_or(self.config.scan.max_depth);
        run.phase(
            ScanPhase::Measure,
            self.measure(&ctx, max_depth, &mut acc, &run),
        )
        .await?;

        run.phase(
            ScanPhase::Classify,
            self.classify(&ctx, opts.llm, CloudQuestion::Ask, &mut acc, &run),
        )
        .await?;
        run.phase(ScanPhase::Score, async {
            self.score(&ctx.env, started_at, &mut acc, &run);
        })
        .await?;

        run.phase(ScanPhase::Done, async {
            self.finish(&ctx.env, opts, max_depth, acc, started_at, &run)
        })
        .await?
    }

    /// Collectors in parallel tasks; dropping the future (cancellation) aborts them.
    /// The rules are loaded first; their load issues come before the outcomes.
    async fn collect(
        &self,
        ctx: &CollectContext,
        toggles: &CollectorToggles,
        games: Option<Arc<GamesCollector>>,
    ) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        let mut collectors = self.builtin_collectors(toggles, games, &mut outcomes).await;
        collectors.extend(
            self.collectors
                .iter()
                .filter(|c| enabled(toggles, c.id()))
                .cloned(),
        );
        Self::run_collectors(ctx, collectors, &mut outcomes).await;
        outcomes
    }

    /// Runs `collectors` in parallel tasks and appends their outcomes.
    async fn run_collectors(
        ctx: &CollectContext,
        collectors: Vec<Arc<dyn Collector>>,
        outcomes: &mut Vec<Outcome>,
    ) {
        let mut tasks = JoinSet::new();
        let mut ids = HashMap::new();
        for collector in collectors {
            let ctx = ctx.clone();
            let id = collector.id();
            let handle = tasks.spawn(async move { collector.collect(&ctx).await });
            ids.insert(handle.id(), id);
        }
        let name = |task| ids.get(&task).copied().unwrap_or("unknown");
        while let Some(joined) = tasks.join_next_with_id().await {
            let outcome = match joined {
                Ok((task, result)) => Outcome::new(name(task), result),
                Err(error) => Outcome::from_join(name(error.id()), &error),
            };
            outcomes.extend(outcome);
        }
    }

    /// Post-collectors one after another, each seeing the results so far.
    async fn post_collect(
        &self,
        ctx: &CollectContext,
        toggles: &CollectorToggles,
        acc: &Accumulated,
    ) -> Vec<Outcome> {
        let mut findings = acc.findings.clone();
        let mut claimed = acc.claimed.clone();
        let mut outcomes = Vec::new();
        for collector in self
            .all_post_collectors()
            .filter(|c| enabled(toggles, c.id()))
        {
            let collector = Arc::clone(collector);
            let ctx = ctx.clone();
            let id = collector.id();
            let (task_findings, task_claimed) = (findings.clone(), claimed.clone());
            // A separate task, so that a panic becomes an issue; the JoinSet
            // aborts it when the future is dropped on cancellation.
            let mut task = JoinSet::new();
            task.spawn(async move {
                let prior = PriorResults {
                    findings: &task_findings,
                    claimed: &task_claimed,
                };
                collector.collect(&ctx, &prior).await
            });
            let outcome = match task.join_next().await {
                Some(Ok(result)) => Outcome::new(id, result),
                Some(Err(error)) => Outcome::from_join(id, &error),
                None => None,
            };
            if let Some(Outcome::Output(out)) = &outcome {
                findings.extend(out.findings.iter().cloned());
                claimed.extend(out.claimed_paths.iter().cloned());
            }
            outcomes.extend(outcome);
        }
        outcomes
    }

    /// Sizes of the findings (SPEC-01 §4.4 `Measure`, SPEC-03 §4.3): `measure_all`
    /// on a blocking thread; its issues go to the report and to the events.
    async fn measure(
        &self,
        ctx: &CollectContext,
        max_depth: u32,
        acc: &mut Accumulated,
        run: &Run<'_>,
    ) {
        let excludes = match ExcludeSet::with_user(&ctx.env, &self.config.scan.exclude_globs) {
            Ok(set) => set,
            Err(error) => {
                let mut issue = issue(
                    "engine",
                    "issue.scan.bad_exclude_globs",
                    &redact(&error.to_string(), &ctx.env),
                );
                issue.severity = IssueSeverity::Warning;
                acc.push_issue(issue, run);
                ExcludeSet::builtin(&ctx.env)
            }
        };
        let opts = MeasureOptions::new(Arc::new(excludes), max_depth);
        let mut findings = std::mem::take(&mut acc.findings);
        // Kept to restore the findings if the blocking task panics.
        let backup = findings.clone();
        let scanner = Arc::clone(&ctx.scanner);
        let events = ctx.events.clone();
        let cancel = ctx.cancel.clone();
        let task = tokio::task::spawn_blocking(move || {
            let issues = measure_all(&*scanner, &mut findings, &opts, &events, &cancel);
            (findings, issues)
        });
        match task.await {
            Ok((findings, issues)) => {
                acc.findings = findings;
                for issue in issues {
                    acc.push_issue(issue, run);
                }
            }
            Err(error) => {
                // The findings stay without stats.
                acc.findings = backup
                    .into_iter()
                    .map(|f| Finding { stats: None, ..f })
                    .collect();
                let error = redact(&error.to_string(), &ctx.env);
                acc.push_issue(issue("engine", "measure.panicked", &error), run);
            }
        }
    }

    fn finish(
        &self,
        env: &Environment,
        opts: ScanOptions,
        max_depth: u32,
        acc: Accumulated,
        started_at: OffsetDateTime,
        run: &Run<'_>,
    ) -> Result<ScanReport, EngineError> {
        // The findings are already in the result order of the `Score` phase
        // (SPEC-09 §4.8): category order, then score descending.
        let Accumulated {
            findings,
            issues,
            unknown_summaries,
            totals,
            ..
        } = acc;
        let mut report = ScanReport {
            schema_version: ScanReport::SCHEMA_VERSION,
            scan_id: Uuid::new_v4(),
            app_version: self.app_version.clone(),
            started_at,
            finished_at: OffsetDateTime::now_utc(),
            environment: EnvironmentSnapshot::from_env(env),
            options: ScanOptionsSnapshot {
                roots: opts
                    .roots
                    .iter()
                    .map(|r| PathTemplate::from_path(r, env))
                    .collect(),
                collectors: opts.collectors,
                llm: opts.llm,
                max_depth: Some(max_depth),
                drives: opts.drives,
                exclude_digest: Some(self.config.scan.exclude_digest()),
            },
            findings,
            unknown_summaries,
            issues,
            totals,
            owner: env.owner_tag(),
        };
        if let Some(dir) = &self.scans_dir {
            if let Err(error) = reports::save(dir, &report) {
                let issue = issue(
                    "engine",
                    "report.save_failed",
                    &redact(&error.to_string(), env),
                );
                run.send(Event::Issue {
                    issue: issue.clone(),
                });
                // Only in the returned report: this one is not saved.
                report.issues.push(issue);
            }
        }
        Ok(report)
    }
}

fn enabled(toggles: &CollectorToggles, id: &str) -> bool {
    match id {
        "rules" => toggles.rules,
        "games" => toggles.games,
        "system" => toggles.system,
        "heuristics" => toggles.heuristics,
        _ => true,
    }
}

pub(crate) fn issue(source: &str, message_key: &str, error: &str) -> ScanIssue {
    ScanIssue {
        severity: IssueSeverity::Error,
        source: source.to_owned(),
        path: None,
        message_key: message_key.to_owned(),
        message_args: BTreeMap::from([("error".to_owned(), error.to_owned())]),
    }
}

/// Result of one collector.
enum Outcome {
    Output(CollectOutput),
    Failed(ScanIssue),
}

impl Outcome {
    fn new(id: &str, result: Result<CollectOutput, CollectorError>) -> Option<Self> {
        Some(match result {
            Ok(out) => Outcome::Output(out),
            Err(error) => Outcome::Failed(issue(id, "collector.failed", &error.to_string())),
        })
    }

    /// A task that panicked; a cancelled task gives nothing.
    fn from_join(id: &str, error: &JoinError) -> Option<Self> {
        error
            .is_panic()
            .then(|| Outcome::Failed(issue(id, "collector.panicked", &error.to_string())))
    }
}

#[derive(Default)]
struct Accumulated {
    findings: Vec<Finding>,
    claimed: PathSet,
    issues: Vec<ScanIssue>,
    /// Summaries of the `Unknown` findings of the heuristics (SPEC-07 FR-07-08).
    unknown_summaries: Vec<FolderSummary>,
    /// Totals of the `Score` phase (SPEC-09 §4.9).
    totals: Totals,
}

impl Accumulated {
    fn push_issue(&mut self, issue: ScanIssue, run: &Run<'_>) {
        run.send(Event::Issue {
            issue: issue.clone(),
        });
        self.issues.push(issue);
    }

    fn extend(&mut self, outcomes: Vec<Outcome>, run: &Run<'_>) {
        for outcome in outcomes {
            let out = match outcome {
                Outcome::Output(out) => out,
                Outcome::Failed(issue) => CollectOutput {
                    issues: vec![issue],
                    ..CollectOutput::default()
                },
            };
            if !out.findings.is_empty() {
                let count = u32::try_from(out.findings.len()).unwrap_or(u32::MAX);
                run.send(Event::FindingsAdded { count });
            }
            for issue in &out.issues {
                run.send(Event::Issue {
                    issue: issue.clone(),
                });
            }
            self.findings.extend(out.findings);
            self.claimed.extend(out.claimed_paths);
            self.issues.extend(out.issues);
            self.unknown_summaries.extend(out.unknown_summaries);
        }
    }
}
