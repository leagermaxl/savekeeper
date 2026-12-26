//! The question before a cloud classification (SPEC-08 §4.8, §6.2, T-08-16):
//! `ScanPipeline::with_cloud_confirmation` with a cloud `MockClassifier`.

use sk_engine::{CloudConfirmation, RequestPreview};
use tokio::sync::Notify;

use super::*;

/// Answers `answer` and records the previews it was shown.
struct Answer {
    answer: bool,
    previews: Mutex<Vec<RequestPreview>>,
}

impl Answer {
    fn new(answer: bool) -> Arc<Self> {
        Arc::new(Self {
            answer,
            previews: Mutex::new(Vec::new()),
        })
    }

    fn previews(&self) -> Vec<RequestPreview> {
        self.previews.lock().unwrap().clone()
    }
}

#[async_trait]
impl CloudConfirmation for Answer {
    async fn confirm(&self, preview: &RequestPreview) -> bool {
        self.previews.lock().unwrap().push(preview.clone());
        self.answer
    }
}

/// Never answers; `asked` tells that the question is open.
#[derive(Default)]
struct Silent {
    asked: Notify,
}

#[async_trait]
impl CloudConfirmation for Silent {
    async fn confirm(&self, _: &RequestPreview) -> bool {
        self.asked.notify_one();
        std::future::pending().await
    }
}

struct Panicking;

#[async_trait]
impl CloudConfirmation for Panicking {
    async fn confirm(&self, _: &RequestPreview) -> bool {
        panic!("test panic")
    }
}

fn asking(
    config: Config,
    mock: &Arc<MockClassifier>,
    hook: Arc<dyn CloudConfirmation>,
    dir: &TempDir,
) -> ScanPipeline {
    pipeline(config, Arc::new(mem_fs()), mock.clone())
        .with_cloud_confirmation(hook)
        .with_data_dir(dir.path().to_path_buf())
}

#[tokio::test]
async fn consent_sends_the_previewed_items() {
    let dir = data_dir();
    let mock = Arc::new(mock().with_local(false));
    let hook = Answer::new(true);
    let p = asking(Config::default(), &mock, hook.clone(), &dir);
    let (report, _) = scan(&p, LlmMode::Cloud).await;
    assert!(report.issues.is_empty(), "{:?}", report.issues);
    assert_eq!(by_title(&report, "Foo").category, Category::AppConfig);

    let previews = hook.previews();
    assert_eq!(previews.len(), 1, "asked once per scan");
    let preview = &previews[0];
    assert_eq!(
        (preview.provider.as_str(), preview.is_local),
        ("mock", false)
    );
    assert_eq!((preview.item_count, preview.peek_count), (2, 0));
    let shown: Vec<&str> = preview
        .sample
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(mock.calls().concat(), shown);
}

#[tokio::test]
async fn refusal_sends_nothing() {
    let dir = data_dir();
    let mock = Arc::new(mock().with_local(false));
    let hook = Answer::new(false);
    let p = asking(Config::default(), &mock, hook.clone(), &dir);
    let (report, events) = scan(&p, LlmMode::Cloud).await;
    assert_eq!(hook.previews().len(), 1);
    assert_eq!(mock.call_count(), 0);
    assert_eq!(keys(&report), ["llm.cloud_declined"]);
    let args: Vec<(&str, &str)> = report.issues[0]
        .message_args
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(
        args,
        [("count", "2"), ("model", "mock"), ("provider", "mock")]
    );
    assert_eq!(by_title(&report, "Foo").category, Category::Unknown);
    assert_eq!(report.unknown_summaries.len(), 2);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Issue { issue } if issue.message_key == "llm.cloud_declined"
    )));
}

#[tokio::test]
async fn a_panicking_hook_is_a_refusal() {
    let dir = data_dir();
    let mock = Arc::new(mock().with_local(false));
    let p = asking(Config::default(), &mock, Arc::new(Panicking), &dir);
    let (report, _) = scan(&p, LlmMode::Cloud).await;
    assert_eq!(keys(&report), ["llm.cloud_declined"]);
    assert_eq!(mock.call_count(), 0);
}

#[tokio::test]
async fn no_question_when_none_is_needed() {
    // A refusal: a question asked by mistake would also stop the classifier.
    let hook = Answer::new(false);

    let dir = data_dir();
    let local = Arc::new(mock());
    let p = asking(Config::default(), &local, hook.clone(), &dir);
    scan(&p, LlmMode::Local).await;
    assert_eq!(local.call_count(), 1, "local provider");

    let dir = data_dir();
    let cloud = Arc::new(mock().with_local(false));
    let mut config = Config::default();
    config.llm.confirm_cloud_each_scan = false;
    let p = asking(config, &cloud, hook.clone(), &dir);
    scan(&p, LlmMode::Cloud).await;
    assert_eq!(cloud.call_count(), 1, "`confirm_cloud_each_scan = false`");

    // The same data folder: everything is in the cache.
    let p = asking(Config::default(), &cloud, hook.clone(), &dir);
    let (report, _) = scan(&p, LlmMode::Cloud).await;
    assert!(report.issues.is_empty(), "{:?}", report.issues);
    assert_eq!(by_title(&report, "Foo").category, Category::AppConfig);
    assert_eq!(cloud.call_count(), 1);

    assert!(hook.previews().is_empty());
}

#[tokio::test]
async fn cancellation_ends_the_wait_for_an_answer() {
    sk_testkit::in_time(Duration::from_secs(1), cancel_during_the_question).await;
}

async fn cancel_during_the_question() -> Duration {
    let dir = data_dir();
    let mock = Arc::new(mock().with_local(false));
    let hook = Arc::new(Silent::default());
    let p = asking(Config::default(), &mock, hook.clone(), &dir);
    let (tx, _rx) = unbounded_channel();
    let cancel = CancellationToken::new();
    let opts = ScanOptions {
        llm: LlmMode::Cloud,
        ..ScanOptions::default()
    };
    let canceller = async {
        hook.asked.notified().await;
        cancel.cancel();
        Instant::now()
    };
    let (result, cancelled_at) = tokio::join!(p.run(opts, tx, cancel.clone()), canceller);
    assert!(matches!(result, Err(EngineError::Cancelled)), "{result:?}");
    let elapsed = cancelled_at.elapsed();
    assert_eq!(mock.call_count(), 0);
    elapsed
}

#[tokio::test]
async fn peek_count_covers_items_outside_the_sample() {
    const NAMES: [&str; 5] = ["App1", "App2", "App3", "App4", "App5"];
    for (allowed, expected) in [(true, 4), (false, 0)] {
        let dir = data_dir();
        let mut fs = MemFs::new();
        // `App1` (and `Foo`, `Bar` of the pipeline) have nothing to peek into.
        for name in &NAMES[1..] {
            let file = app_data(name).join("settings.ini");
            fs.add_file(
                file.to_str().unwrap(),
                9,
                "2026-10-01T00:00:00Z",
                Some(b"volume=3\n"),
            );
        }
        let mut config = Config::default();
        config.llm.allow_content_peek_cloud = allowed;
        let hook = Answer::new(false);
        let mock = Arc::new(mock().with_local(false));
        let p = asking(config, &mock, hook.clone(), &dir)
            .with_scanner(Arc::new(fs))
            .with_post_collector(Arc::new(Unknowns(
                NAMES.iter().map(|n| (*n, "settings.ini")).collect(),
            )));
        scan(&p, LlmMode::Cloud).await;
        let preview = hook.previews().remove(0);
        assert_eq!(preview.sample.len(), 3);
        assert_eq!(preview.peek_count, expected, "allowed: {allowed}");
    }
}
