//! A real pipeline with fake collectors, without the profile of the user.

use std::collections::BTreeSet;

use async_trait::async_trait;
use serde_json::{json, Value};
use sk_core::collector::{CollectContext, CollectOutput, Collector, PostCollector, PriorResults};
use sk_core::env::{EnvError, Environment};
use sk_core::error::CollectorError;
use sk_core::model::{Category, Finding, FindingId, ScanReport};
use sk_core::registry::MemRegistry;
use sk_core::CancellationToken;
use sk_llm::mock::MockClassifier;

use super::*;
use crate::jobs::test_page::Page;
use crate::test_report::{finding, summary};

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
        let unknown = self.findings.iter();
        let unknown = unknown.filter(|finding| finding.category == Category::Unknown);
        CollectOutput {
            unknown_summaries: unknown.map(|it| summary(&it.title)).collect(),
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
        self.start_with(findings, until, ScanOptions::default(), |pipeline| pipeline)
    }

    /// [`Self::start`] with other options and with a pipeline changed by `adjust`.
    fn start_with(
        &self,
        findings: Vec<Finding>,
        until: Option<CancellationToken>,
        options: ScanOptions,
        adjust: impl FnOnce(ScanPipeline) -> ScanPipeline + Send + 'static,
    ) -> JobId {
        let mut env = Environment::fake(&self.dir.path().join("pc"));
        env.drives.clear();
        let rules = Arc::new(Fake {
            id: "rules",
            findings,
            until,
        });
        start_with(self.page.handle(), options, |pipeline| {
            adjust(pipeline)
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
        json!({ "job": job, "kind": "scan", "outcome": "ok", "error": null })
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
        json!({ "job": job, "kind": "scan", "outcome": "cancelled", "error": null })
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

/// Starts a scan that wants to send an unknown folder to a cloud, up to its question.
fn asking(scans: &Scans) -> (JobId, Arc<MockClassifier>, Value) {
    let cloud = Arc::new(MockClassifier::new().with_local(false));
    let options = ScanOptions {
        llm: sk_core::model::LlmMode::Cloud,
        ..ScanOptions::default()
    };
    let unknown = vec![finding(r"{HOME}\Strange", Category::Unknown)];
    let classifier = Arc::clone(&cloud);
    let adjust = |pipeline: ScanPipeline| pipeline.with_classifier(classifier);
    let job = scans.start_with(unknown, None, options, adjust);
    let events = scans
        .page
        .until(|(name, _)| *name == "sk://cloud-confirmation");
    let question = events.last().unwrap().1["confirmation"].clone();
    (job, cloud, question)
}

fn issue_keys(scans: &Scans) -> Vec<String> {
    let report = scans.report().unwrap();
    let keys = report.issues.iter().map(|issue| issue.message_key.clone());
    keys.filter(|key| key.starts_with("llm.")).collect()
}

/// SPEC-11 FR-11-20.
#[test]
fn a_scan_sends_what_the_user_agrees_to() {
    let scans = Scans::new();
    let (job, cloud, question) = asking(&scans);
    assert_eq!(question["job"], json!(job));
    assert_eq!(question["item_count"], 1);
    assert_eq!(cloud.call_count(), 0, "nothing before the answer");
    let state = scans.page.state();
    let pending = state.jobs.cloud_confirmation();
    assert_eq!(serde_json::to_value(pending).unwrap(), question);
    let progress = state.jobs.scan_progress(Instant::now()).unwrap();
    assert_eq!(progress.state, crate::progress::ScanRunState::WaitingCloud);

    state.jobs.answer_about_cloud(job, true).unwrap();
    scans.page.until_end(job);
    // A vague answer is asked for once more.
    let sent: BTreeSet<_> = cloud.calls().concat().into_iter().collect();
    let shown = question["sample"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(sent, BTreeSet::from([shown]));
    assert!(!issue_keys(&scans).contains(&"llm.cloud_declined".to_owned()));
}

#[test]
fn a_refusal_sends_nothing_and_the_scan_goes_on() {
    let scans = Scans::new();
    let (job, cloud, _) = asking(&scans);
    let state = scans.page.state();
    state.jobs.answer_about_cloud(job, false).unwrap();
    let events = scans.page.until_end(job);
    assert_eq!(events.last().unwrap().1["outcome"], "ok");
    assert_eq!(cloud.call_count(), 0);
    assert_eq!(issue_keys(&scans), ["llm.cloud_declined"]);
}

#[test]
fn a_scan_that_is_stopped_takes_its_question_along() {
    let scans = Scans::new();
    let (job, cloud, _) = asking(&scans);
    let state = scans.page.state();
    state.jobs.cancel(job);
    assert_eq!(state.jobs.cloud_confirmation(), None);
    let answer = state.jobs.answer_about_cloud(job, true);
    assert_eq!(answer, Err(CmdError::new("not_pending")));
    let events = scans.page.until_end(job);
    assert_eq!(events.last().unwrap().1["outcome"], "cancelled");
    assert_eq!(cloud.call_count(), 0);
}
