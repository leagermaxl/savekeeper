//! `ScanPipeline::run` keeps the computer awake (SPEC-01 T-01-11). The fake
//! request reports to the event channel of the scan, so its place among the
//! phases is exact.

use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use sk_core::collector::{CollectContext, CollectOutput, Collector};
use sk_core::config::Config;
use sk_core::env::EnvError;
use sk_core::error::{CollectorError, EngineError};
use sk_core::events::{Event, EventSink, ScanPhase};
use sk_core::model::{LlmMode, ScanReport};
use sk_core::CancellationToken;
use sk_llm::mock::MockClassifier;
use sk_llm::RequestPreview;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use tokio::sync::Notify;

use super::*;
use crate::pipeline::classify::tests::{data_dir, pipeline};
use crate::pipeline::{issue, Run};
use crate::{CloudConfirmation, ScanOptions, ScanPipeline};

/// Reports `mark` among the events of the scan.
fn mark(events: &EventSink, mark: &str) {
    let _ = events.send(Event::Issue {
        issue: issue("test", mark, ""),
    });
}

struct Held(EventSink);

impl Drop for Held {
    fn drop(&mut self) {
        mark(&self.0, "asleep");
    }
}

/// Reports `awake`, and `asleep` when dropped.
fn fake(events: &EventSink) -> Request {
    let events = events.clone();
    Arc::new(move || {
        mark(&events, "awake");
        Ok(Box::new(Held(events.clone())))
    })
}

/// Marks and phases so far, in their order.
fn timeline(rx: &mut UnboundedReceiver<Event>) -> Vec<String> {
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        match event {
            Event::PhaseStarted { phase } => out.push(format!("{phase:?}")),
            Event::PhaseFinished { phase, .. } => out.push(format!("/{phase:?}")),
            Event::Issue { issue } if issue.source == "test" => out.push(issue.message_key),
            _ => {}
        }
    }
    out
}

/// A scan with one unknown folder and a cloud classifier.
struct World {
    pipeline: ScanPipeline,
    events: EventSink,
    rx: UnboundedReceiver<Event>,
    cancel: CancellationToken,
    _dir: tempfile::TempDir,
}

impl World {
    fn new() -> Self {
        let dir = data_dir();
        let (events, rx) = unbounded_channel();
        let mut pipeline = pipeline(Config::default(), dir.path())
            .with_classifier(Arc::new(MockClassifier::new().with_local(false)));
        pipeline.keep_awake = fake(&events);
        Self {
            pipeline,
            events,
            rx,
            cancel: CancellationToken::new(),
            _dir: dir,
        }
    }

    fn asking(answer: Answer) -> Self {
        let mut world = Self::new();
        world.pipeline = world.pipeline.with_cloud_confirmation(Arc::new(Hook {
            answer,
            events: world.events.clone(),
        }));
        world
    }

    fn run(&self) -> impl Future<Output = Result<ScanReport, EngineError>> + '_ {
        let opts = ScanOptions {
            llm: LlmMode::Cloud,
            ..ScanOptions::default()
        };
        self.pipeline
            .run(opts, self.events.clone(), self.cancel.clone())
    }
}

enum Answer {
    Is(bool),
    Panic,
    /// Reports the question here and never answers.
    Never(Arc<Notify>),
}

struct Hook {
    answer: Answer,
    events: EventSink,
}

#[async_trait]
impl CloudConfirmation for Hook {
    async fn confirm(&self, _: &RequestPreview) -> bool {
        mark(&self.events, "question");
        match &self.answer {
            Answer::Is(answer) => *answer,
            Answer::Panic => panic!("test panic"),
            Answer::Never(asked) => {
                asked.notify_one();
                std::future::pending().await
            }
        }
    }
}

const BEFORE_CLASSIFY: [&str; 9] = [
    "awake",
    "Environment",
    "/Environment",
    "Collect",
    "/Collect",
    "Heuristics",
    "/Heuristics",
    "Measure",
    "/Measure",
];
const AFTER_CLASSIFY: [&str; 6] = ["/Classify", "Score", "/Score", "Done", "/Done", "asleep"];

fn whole(classify: &[&'static str]) -> Vec<&'static str> {
    [&BEFORE_CLASSIFY, classify, &AFTER_CLASSIFY].concat()
}

#[tokio::test]
async fn awake_in_every_phase_but_not_during_the_question() {
    for answer in [Answer::Is(true), Answer::Is(false), Answer::Panic] {
        let mut world = World::asking(answer);
        world.run().await.unwrap();
        assert_eq!(
            timeline(&mut world.rx),
            whole(&["Classify", "asleep", "question", "awake"])
        );
    }
}

#[tokio::test]
async fn awake_all_the_time_without_a_question() {
    let mut world = World::new();
    world.run().await.unwrap();
    assert_eq!(timeline(&mut world.rx), whole(&["Classify"]));
}

#[tokio::test]
async fn asleep_after_cancellation_during_the_question() {
    let asked = Arc::new(Notify::new());
    let mut world = World::asking(Answer::Never(asked.clone()));
    let canceller = async {
        asked.notified().await;
        world.cancel.cancel();
    };
    let (result, ()) = tokio::join!(world.run(), canceller);
    assert!(matches!(result, Err(EngineError::Cancelled)), "{result:?}");
    // Not awake again.
    let expected = [&BEFORE_CLASSIFY[..], &["Classify", "asleep", "question"]].concat();
    assert_eq!(timeline(&mut world.rx), expected);
}

/// Tells that it runs and never ends; its `id` can panic, which is not
/// caught, unlike a panic of `collect`.
#[derive(Default)]
struct Stuck {
    running: Notify,
    bad_id: AtomicBool,
}

#[async_trait]
impl Collector for Stuck {
    fn id(&self) -> &'static str {
        assert!(!self.bad_id.load(Ordering::Relaxed), "test panic");
        "stuck"
    }
    fn display_key(&self) -> &'static str {
        "collector.stuck"
    }
    async fn collect(&self, _: &CollectContext) -> Result<CollectOutput, CollectorError> {
        self.running.notify_one();
        std::future::pending().await
    }
}

const STOPPED_IN_COLLECT: [&str; 5] = ["awake", "Environment", "/Environment", "Collect", "asleep"];

#[tokio::test]
async fn asleep_after_cancellation_in_a_phase() {
    let stuck = Arc::new(Stuck::default());
    let mut world = World::new();
    world.pipeline = world.pipeline.with_collector(stuck.clone());
    let canceller = async {
        stuck.running.notified().await;
        world.cancel.cancel();
    };
    let (result, ()) = tokio::join!(world.run(), canceller);
    assert!(matches!(result, Err(EngineError::Cancelled)), "{result:?}");
    assert_eq!(timeline(&mut world.rx), STOPPED_IN_COLLECT);
}

#[tokio::test]
async fn asleep_after_the_scan_is_dropped() {
    let stuck = Arc::new(Stuck::default());
    let mut world = World::new();
    world.pipeline = world.pipeline.with_collector(stuck.clone());
    tokio::select! {
        result = world.run() => panic!("{result:?}"),
        () = stuck.running.notified() => {}
    }
    assert_eq!(timeline(&mut world.rx), STOPPED_IN_COLLECT);
}

#[tokio::test]
async fn asleep_after_a_panic() {
    let stuck = Arc::new(Stuck::default());
    let mut world = World::new();
    world.pipeline = world.pipeline.with_collector(stuck.clone());
    stuck.bad_id.store(true, Ordering::Relaxed);
    // The scan takes the rest of `world` with it.
    let mut rx = std::mem::replace(&mut world.rx, unbounded_channel().1);
    let error = tokio::spawn(async move { world.run().await.map(drop) })
        .await
        .unwrap_err();
    assert!(error.is_panic());
    assert_eq!(timeline(&mut rx), STOPPED_IN_COLLECT);
}

/// `run` has no error of a phase that a test can cause (`Environment::detect`
/// reads this machine), so this is a phase that fails as in `run`.
#[tokio::test]
async fn asleep_after_an_error() {
    let (events, mut rx) = unbounded_channel();
    let cancel = CancellationToken::new();
    let scan = async {
        let run = Run {
            events: &events,
            cancel: &cancel,
            awake: Awake::new(&fake(&events)),
        };
        run.phase(ScanPhase::Environment, async {
            Err::<(), _>(EngineError::from(EnvError::MissingHome))
        })
        .await?
    };
    let result: Result<(), EngineError> = scan.await;
    assert!(matches!(result, Err(EngineError::Environment(_))));
    assert_eq!(
        timeline(&mut rx),
        ["awake", "Environment", "/Environment", "asleep"]
    );
}

#[tokio::test]
async fn a_failed_request_does_not_stop_the_scan() {
    let mut world = World::asking(Answer::Is(true));
    // The classifier has no answer, which is an issue of its own.
    let expected = world.run().await.unwrap().issues;
    timeline(&mut world.rx);
    let events = world.events.clone();
    world.pipeline.keep_awake = Arc::new(move || {
        mark(&events, "failed");
        Err(io::Error::other("no power"))
    });
    let report = world.run().await.unwrap();
    assert_eq!(report.issues, expected);
    let seen = timeline(&mut world.rx);
    assert_eq!(seen.iter().filter(|m| *m == "failed").count(), 2);
    assert_eq!(seen.last().map(String::as_str), Some("/Done"));
}

#[test]
fn real_request_can_be_made() {
    drop(system()().unwrap());
}
