//! The heuristics of SPEC-07 in `ScanPipeline` (T-07-01, T-07-05): the
//! built-in `heuristics` post-collector runs in the `Heuristics` phase, its
//! unknown summaries reach the report, and `with_post_collector` replaces it.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use sk_core::collector::{CollectContext, CollectOutput, Collector, PostCollector, PriorResults};
use sk_core::config::Config;
use sk_core::env::{Environment, KnownFolder};
use sk_core::error::CollectorError;
use sk_core::events::{Event, ScanPhase};
use sk_core::model::{
    Category, CollectorToggles, Evidence, EvidenceSource, Finding, FindingId, Sensitivity, Target,
};
use sk_core::registry::MemRegistry;
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;
use sk_engine::{ScanOptions, ScanPipeline};
use sk_heuristics::{HeuristicsCollector, HeuristicsConfig};
use sk_scan::MemFs;
use sk_system::SystemCollector;
use tokio::sync::mpsc::unbounded_channel;

fn env() -> Environment {
    Environment::fake(Path::new(if cfg!(windows) { r"C:\fake" } else { "/fake" }))
}

fn app_data(name: &str) -> PathBuf {
    env().known_folder(KnownFolder::AppData).unwrap().join(name)
}

fn finding(name: &str) -> Finding {
    let target = Target::FileSet {
        root: PathTemplate::parse(&format!(r"{{APPDATA}}\{name}")).unwrap(),
        resolved: app_data(name),
        include: vec![],
        exclude: vec![],
    };
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::AppConfig,
        app: None,
        title: name.to_owned(),
        evidence: vec![Evidence {
            source: EvidenceSource::User,
            message_key: "evidence.test".to_owned(),
            message_args: BTreeMap::new(),
            confidence: 1.0,
            importance: None,
        }],
        stats: None,
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: false,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

/// Replaces the built-in rules: finds and claims `{APPDATA}\Code`.
struct Rules;

#[async_trait]
impl Collector for Rules {
    fn id(&self) -> &'static str {
        "rules"
    }
    fn display_key(&self) -> &'static str {
        "collector.rules"
    }
    async fn collect(&self, _: &CollectContext) -> Result<CollectOutput, CollectorError> {
        Ok(CollectOutput {
            findings: vec![finding("Code")],
            claimed_paths: vec![app_data("Code")],
            ..CollectOutput::default()
        })
    }
}

/// Records how often it ran and whether it saw the claims of the rules.
#[derive(Default)]
struct Probe {
    id: &'static str,
    calls: AtomicUsize,
    saw_claim: AtomicUsize,
}

#[async_trait]
impl PostCollector for Probe {
    fn id(&self) -> &'static str {
        self.id
    }
    async fn collect(
        &self,
        _: &CollectContext,
        prior: &PriorResults<'_>,
    ) -> Result<CollectOutput, CollectorError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if prior.claimed.covers(&app_data("Code").join("User")) && prior.findings.len() == 1 {
            self.saw_claim.fetch_add(1, Ordering::SeqCst);
        }
        Ok(CollectOutput::default())
    }
}

/// Nothing of this machine: fake environment, empty registries, empty file
/// system, no system exporters, a fake `rules` collector.
fn pipeline() -> ScanPipeline {
    ScanPipeline::new(Arc::new(Config::default()))
        .with_environment(env())
        .with_scanner(Arc::new(MemFs::new()))
        .with_rules_registry(Arc::new(MemRegistry::new()))
        .with_games_registry(Arc::new(MemRegistry::new()))
        .with_system_registry(Arc::new(MemRegistry::new()))
        .with_collector(Arc::new(SystemCollector::with_exporters(Vec::new())))
        .with_collector(Arc::new(Rules))
        .with_app_version("test".to_owned())
}

async fn run(pipeline: &ScanPipeline, toggles: CollectorToggles) -> (Vec<String>, Vec<Event>) {
    let (tx, mut rx) = unbounded_channel();
    let opts = ScanOptions {
        collectors: toggles,
        ..ScanOptions::default()
    };
    let report = pipeline
        .run(opts, tx, CancellationToken::new())
        .await
        .unwrap();
    assert!(report.issues.is_empty(), "{:?}", report.issues);
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    let titles = report.findings.into_iter().map(|f| f.title).collect();
    (titles, events)
}

/// T-07-01: the built-in heuristics collector runs in the `Heuristics` phase,
/// on an empty file system without findings or issues of its own, and passes
/// the claims of the collectors on to the post-collectors after it.
#[tokio::test]
async fn builtin_heuristics_run_in_the_heuristics_phase() {
    let probe = Arc::new(Probe {
        id: "after-heuristics",
        ..Probe::default()
    });
    let pipeline = pipeline().with_post_collector(Arc::clone(&probe) as Arc<dyn PostCollector>);
    let (titles, events) = run(&pipeline, CollectorToggles::default()).await;

    assert_eq!(titles, ["Code"]);
    assert_eq!(probe.calls.load(Ordering::SeqCst), 1);
    assert_eq!(probe.saw_claim.load(Ordering::SeqCst), 1);
    let heuristics_phase = events.iter().filter(|e| {
        matches!(
            e,
            Event::PhaseStarted {
                phase: ScanPhase::Heuristics
            } | Event::PhaseFinished {
                phase: ScanPhase::Heuristics,
                ..
            }
        )
    });
    assert_eq!(heuristics_phase.count(), 2);
    let added: u32 = events
        .iter()
        .filter_map(|e| match e {
            Event::FindingsAdded { count } => Some(*count),
            _ => None,
        })
        .sum();
    assert_eq!(added, 1, "only the finding of the rules");
}

/// A post-collector with the id `heuristics` replaces the built-in one;
/// switching the heuristics off skips it.
#[tokio::test]
async fn with_post_collector_replaces_builtin_heuristics() {
    let probe = Arc::new(Probe {
        id: "heuristics",
        ..Probe::default()
    });
    let pipeline = pipeline().with_post_collector(Arc::clone(&probe) as Arc<dyn PostCollector>);
    run(&pipeline, CollectorToggles::default()).await;
    assert_eq!(probe.calls.load(Ordering::SeqCst), 1);
    assert_eq!(probe.saw_claim.load(Ordering::SeqCst), 1);

    let off = CollectorToggles {
        heuristics: false,
        ..CollectorToggles::default()
    };
    let (titles, _) = run(&pipeline, off).await;
    assert_eq!(titles, ["Code"]);
    assert_eq!(probe.calls.load(Ordering::SeqCst), 1);
}

/// An explicitly added `HeuristicsCollector` works as the built-in one.
#[tokio::test]
async fn explicit_heuristics_collector_runs() {
    let collector = HeuristicsCollector::new(HeuristicsConfig::default());
    let pipeline = pipeline().with_post_collector(Arc::new(collector));
    let (titles, _) = run(&pipeline, CollectorToggles::default()).await;
    assert_eq!(titles, ["Code"]);
}

/// T-07-05 (FR-07-08): H-UNK of the built-in heuristics gives one finding per
/// unclaimed folder of `{APPDATA}`; the summaries of the `Unknown` ones reach
/// `ScanReport::unknown_summaries`.
#[tokio::test]
async fn unknown_folders_reach_the_report() {
    let mut fs = MemFs::new();
    for (name, file) in [
        ("Code", "settings.json"),
        ("Mystery", "data.bin"),
        ("Tool", "config.json"),
    ] {
        fs.add_file(
            app_data(name).join(file).to_str().unwrap(),
            100,
            "-1d",
            None,
        );
    }
    let pipeline = pipeline().with_scanner(Arc::new(fs));
    let report = pipeline
        .run(
            ScanOptions::default(),
            unbounded_channel().0,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(report.issues.is_empty(), "{:?}", report.issues);

    let mut found: Vec<_> = report
        .findings
        .iter()
        .map(|f| (f.title.as_str(), f.category))
        .collect();
    found.sort();
    // `Code` is claimed by the rules.
    assert_eq!(
        found,
        [
            ("Code", Category::AppConfig),
            ("Mystery", Category::Unknown),
            ("Tool", Category::AppConfig)
        ]
    );
    let summaries: Vec<_> = report
        .unknown_summaries
        .iter()
        .map(|s| s.path.as_str())
        .collect();
    assert_eq!(summaries, [r"{APPDATA}\Mystery"]);
}

/// T-07-15: the drives and roots of `ScanOptions` reach the walk and the
/// report; a missing drive is one warning, in the report and as an event.
#[tokio::test]
async fn the_chosen_drives_reach_the_walk_and_the_report() {
    let root = PathBuf::from(if cfg!(windows) { r"Q:\Mine" } else { "/mine" });
    let mut fs = MemFs::new();
    for file in [
        env().known_folders[&KnownFolder::Home].join("x"),
        root.join("a.docx"),
    ] {
        fs.add_file(
            file.to_str().unwrap(),
            30 << 20,
            "2026-01-01T00:00:00Z",
            None,
        );
    }
    // The system drive of the fake environment has no root outside Windows.
    fs.add_dir("C:\\");
    let pipeline = pipeline().with_scanner(Arc::new(fs));
    let opts = ScanOptions {
        drives: Some(vec!['x', 'X']),
        roots: vec![root.clone()],
        ..ScanOptions::default()
    };
    let (tx, mut rx) = unbounded_channel();
    let report = pipeline
        .run(opts, tx, CancellationToken::new())
        .await
        .unwrap();
    let [issue] = report.issues.as_slice() else {
        panic!("{:?}", report.issues)
    };
    assert_eq!(issue.message_key, "issue.scan.drive_missing");
    assert_eq!(issue.message_args["drive"], "X");
    let mut events = 0;
    while let Ok(event) = rx.try_recv() {
        events += usize::from(matches!(event, Event::Issue { .. }));
    }
    assert_eq!(events, 1);
    assert_eq!(report.options.drives, Some(vec!['x', 'X']));
    assert!(report.findings.iter().any(|f| matches!(
        &f.target,
        Target::FileSet { resolved, .. } if *resolved == root
    )));
}
