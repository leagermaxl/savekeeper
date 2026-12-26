//! A real pipeline with fake collectors, without the profile of the user.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use async_trait::async_trait;
use serde_json::{json, Value};
use sk_core::collector::{CollectContext, CollectOutput, Collector, PostCollector, PriorResults};
use sk_core::env::{EnvError, Environment};
use sk_core::error::CollectorError;
use sk_core::model::{
    Category, Evidence, EvidenceSource, Finding, FindingId, ScanReport, Sensitivity, Target,
};
use sk_core::registry::MemRegistry;
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;

use super::*;
use crate::jobs::test_page::Page;

/// Instead of a built-in collector.
struct Fake {
    id: &'static str,
    findings: Vec<Finding>,
    /// Works until it is cancelled.
    until: Option<CancellationToken>,
}

impl Fake {
    fn empty(id: &'static str) -> Arc<Self> {
        Arc::new(Self {
            id,
            findings: vec![],
            until: None,
        })
    }

    async fn output(&self) -> CollectOutput {
        if let Some(until) = &self.until {
            until.cancelled().await;
        }
        CollectOutput {
            findings: self.findings.clone(),
            ..CollectOutput::default()
        }
    }
}

#[async_trait]
impl Collector for Fake {
    fn id(&self) -> &'static str {
        self.id
    }
    fn display_key(&self) -> &'static str {
        "collector.fake"
    }
    async fn collect(&self, _: &CollectContext) -> Result<CollectOutput, CollectorError> {
        Ok(self.output().await)
    }
}

#[async_trait]
impl PostCollector for Fake {
    fn id(&self) -> &'static str {
        self.id
    }
    async fn collect(
        &self,
        _: &CollectContext,
        _: &PriorResults<'_>,
    ) -> Result<CollectOutput, CollectorError> {
        Ok(self.output().await)
    }
}

fn finding(template: &str, category: Category) -> Finding {
    let target = Target::FileSet {
        root: PathTemplate::parse(template).unwrap(),
        resolved: PathBuf::new(),
        include: vec![],
        exclude: vec![],
    };
    Finding {
        id: FindingId::for_target(&target),
        target,
        category,
        app: None,
        title: template.to_owned(),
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

/// A page and a folder for the data and for the fake profile.
struct Scans {
    page: Page,
    dir: tempfile::TempDir,
}

impl Scans {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir {
            root: dir.path().join("data"),
            config_path: dir.path().join("config.json"),
            portable: true,
        };
        let page = Page::new(AppState::new(Ok(data), None));
        Self { page, dir }
    }

    /// Starts a scan that finds `findings`, after `until`.
    fn start(&self, findings: Vec<Finding>, until: Option<CancellationToken>) -> JobId {
        let mut env = Environment::fake(&self.dir.path().join("pc"));
        env.drives.clear();
        let rules = Arc::new(Fake {
            id: "rules",
            findings,
            until,
        });
        start_with(self.page.handle(), ScanOptions::default(), |pipeline| {
            pipeline
                .with_environment(env)
                .with_rules_registry(Arc::new(MemRegistry::new()))
                .with_games_registry(Arc::new(MemRegistry::new()))
                .with_system_registry(Arc::new(MemRegistry::new()))
                .with_network(false)
                .with_collector(rules)
                .with_collector(Fake::empty("games"))
                .with_collector(Fake::empty("system"))
                .with_post_collector(Fake::empty("heuristics"))
        })
        .unwrap()
    }

    fn report(&self) -> Option<Arc<ScanReport>> {
        let state = self.page.state().inner();
        state.current_report.read().unwrap().clone()
    }

    fn selection(&self) -> BTreeSet<FindingId> {
        let state = self.page.state().inner();
        state.selection.read().unwrap().clone()
    }

    fn saved_reports(&self) -> usize {
        std::fs::read_dir(self.dir.path().join("data/scans")).map_or(0, |dir| {
            dir.filter(|entry| {
                let name = entry.as_ref().unwrap().file_name();
                let name = name.to_string_lossy();
                name.ends_with(".json") && !name.contains(".summary")
            })
            .count()
        })
    }
}

#[test]
fn a_scan_opens_its_report_with_the_recommended_selection() {
    let scans = Scans::new();
    let keys = finding(r"{HOME}\.ssh", Category::Credentials);
    let cache = finding(r"{LOCALAPPDATA}\Cache", Category::Cache);
    let job = scans.start(vec![keys.clone(), cache.clone()], None);
    let events = scans.page.until_end(job);
    assert_eq!(
        events.last().unwrap().1,
        json!({ "job": job, "outcome": "ok", "error": null })
    );

    let report = scans.report().unwrap();
    assert_eq!(report.findings.len(), 2);
    assert_eq!(report.app_version, sk_core::version::full());
    let recommended: BTreeSet<_> = report
        .findings
        .iter()
        .filter(|finding| finding.default_selected)
        .map(|finding| finding.id.clone())
        .collect();
    assert_eq!(recommended, BTreeSet::from([keys.id]));
    assert_eq!(scans.selection(), recommended);
    assert_eq!(scans.saved_reports(), 1);
    let progress = scans.page.state().jobs.scan_progress(Instant::now());
    assert_eq!(progress, None, "the screen is not needed any more");

    // The page saw the stages one after another and the number of findings.
    let snapshots: Vec<_> = events
        .iter()
        .filter(|(name, _)| *name == "sk://scan-progress")
        .map(|(_, payload)| payload)
        .collect();
    let last = snapshots.last().unwrap();
    assert_eq!(last["state"], json!({ "kind": "finishing" }));
    assert_eq!(last["found"], 2);
    assert!(events
        .iter()
        .all(|(_, payload)| payload["job"] == json!(job)));
}

/// A page that loads in the middle of a scan needs only the snapshot.
#[test]
fn the_screen_can_be_rebuilt_in_the_middle_of_a_scan() {
    let scans = Scans::new();
    let until = CancellationToken::new();
    let job = scans.start(vec![], Some(until.clone()));
    scans.page.until(|(_, payload)| {
        payload["event"] == json!({ "type": "phase_started", "phase": "collect" })
    });
    let snapshot = scans
        .page
        .state()
        .jobs
        .scan_progress(Instant::now())
        .unwrap();
    let snapshot = serde_json::to_value(snapshot).unwrap();
    assert_eq!(snapshot["job"], json!(job));
    assert_eq!(snapshot["state"], json!({ "kind": "running" }));
    let stages: Vec<_> = snapshot["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|stage| (stage["stage"].clone(), stage["status"].clone()))
        .collect();
    assert_eq!(
        stages,
        [
            (json!("known"), json!("running")),
            (json!("folders"), json!("pending")),
            (json!("sizes"), json!("pending")),
        ]
    );
    until.cancel();
    scans.page.until_end(job);
}

#[test]
fn a_stopped_scan_leaves_the_open_report() {
    let scans = Scans::new();
    let first = scans.start(vec![finding(r"{HOME}\.ssh", Category::Credentials)], None);
    scans.page.until_end(first);
    let (report, selection) = (scans.report().unwrap(), scans.selection());

    let job = scans.start(vec![], Some(CancellationToken::new()));
    scans.page.until(|(_, payload)| {
        payload["event"] == json!({ "type": "phase_started", "phase": "collect" })
    });
    scans.page.state().jobs.cancel(job);
    let events = scans.page.until_end(job);
    assert_eq!(
        events.last().unwrap().1,
        json!({ "job": job, "outcome": "cancelled", "error": null })
    );
    assert_eq!(scans.report().unwrap().scan_id, report.scan_id);
    assert_eq!(scans.selection(), selection);
    assert_eq!(scans.saved_reports(), 1, "nothing is saved");
}

/// SPEC-11 §4.3: a pipeline shared by all scans would keep the config it was made with.
#[test]
fn the_next_scan_sees_the_changed_config() {
    let scans = Scans::new();
    let digest = || {
        let job = scans.start(vec![], None);
        scans.page.until_end(job);
        scans.report().unwrap().options.exclude_digest.clone()
    };
    let before = digest();
    let mut config = Config::default();
    config.scan.exclude_globs = vec!["**/old/**".to_owned()];
    let expected = config.scan.exclude_digest();
    *scans.page.state().config.write().unwrap() = Arc::new(config);
    assert_ne!(before.as_deref(), Some(&*expected));
    assert_eq!(digest().as_deref(), Some(&*expected));
}

#[test]
fn without_a_data_folder_there_is_no_scan() {
    let error = CmdError::new("no_data_dir");
    let page = Page::new(AppState::new(Err(error.clone()), None));
    let answer = start(page.handle(), ScanOptions::default());
    assert_eq!(answer, Err(error));
    assert_eq!(page.state().jobs.scan_progress(Instant::now()), None);
}

/// SPEC-11 §4.18: codes without any details.
#[test]
fn reasons_of_a_failed_scan() {
    let secret = || r"C:\Users\Secret".to_owned();
    for (error, code) in [
        (
            EngineError::Environment(EnvError::MissingHome),
            "scan_environment",
        ),
        (EngineError::Report(secret()), "scan_internal"),
        (
            EngineError::Collector(CollectorError::Other(secret())),
            "scan_internal",
        ),
    ] {
        let JobError::Failed(error) = failure(error) else {
            panic!("{code} is not a cancellation");
        };
        assert_eq!(error, CmdError::new(code));
    }
    assert!(matches!(
        failure(EngineError::Cancelled),
        JobError::Cancelled
    ));
}

#[test]
fn a_crashed_scan_can_be_started_again() {
    let scans = Scans::new();
    let job = start_with(scans.page.handle(), ScanOptions::default(), |_| {
        panic!("no pipeline")
    })
    .unwrap();
    let events = scans.page.until_end(job);
    let end = &events.last().unwrap().1;
    assert_eq!(end["outcome"], "error");
    assert_eq!(end["error"]["code"], "scan_internal");
    assert_ne!(
        scans.page.state().jobs.scan_progress(Instant::now()),
        None,
        "the error stays on the screen"
    );

    let next = scans.start(vec![], None);
    let events = scans.page.until_end(next);
    assert_eq!(events.last().unwrap().1["error"], Value::Null);
}
