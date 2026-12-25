//! `ScanPipeline::evaluate_single` (SPEC-01 §4.4).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use sk_core::collector::{CollectContext, CollectOutput, Collector};
use sk_core::config::Config;
use sk_core::error::{CollectorError, EngineError};
use sk_core::model::LlmMode;
use sk_core::registry::MemRegistry;
use sk_core::CancellationToken;
use sk_engine::{CloudConfirmation, RequestPreview, ScanPipeline};
use sk_llm::mock::MockClassifier;
use sk_llm::Classification;
use tempfile::TempDir;

use super::*;

/// Replaces the built-in rules with fixed findings.
struct Rules(Vec<Finding>);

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
            findings: self.0.clone(),
            ..CollectOutput::default()
        })
    }
}

fn pipeline(config: Config, fs: MemFs, rules: Vec<Finding>) -> ScanPipeline {
    ScanPipeline::new(Arc::new(config))
        .with_scanner(Arc::new(fs))
        .with_collector(Arc::new(Rules(rules)))
        .with_network(false)
}

async fn evaluate(p: &ScanPipeline, rel: &str) -> Result<Finding, EngineError> {
    p.evaluate_single(at(rel), &env(), CancellationToken::new())
        .await
}

/// What every result must be (SPEC-01 §4.4).
fn assert_whole_and_selected(f: &Finding, rel: &str) {
    assert_eq!(f.target, file_set(rel, &[], &[]));
    assert_eq!(f.id, FindingId::for_target(&f.target));
    assert!(f.default_selected);
    assert!(f.score.is_some() && f.stats.is_some());
    // The most authoritative one, so it comes first (SPEC-09 §4.2).
    assert_eq!(f.evidence[0].source, EvidenceSource::User);
    assert_eq!(f.evidence[0].message_key, "evidence.user_added");
    assert!(f.evidence.len() > 1, "the reason of the category stays");
}

#[tokio::test]
async fn an_unexplained_folder_is_judged_by_the_heuristics() {
    let fs = files(&["Stuff/a.sav", "Stuff/logs/b.log"]);
    let p = pipeline(Config::default(), fs, vec![]);
    let f = evaluate(&p, "Stuff").await.unwrap();
    assert_whole_and_selected(&f, "Stuff");
    assert_eq!(f.title, "Stuff");
    // Logs included: everything in the folder.
    assert_eq!(f.stats.as_ref().unwrap().total_bytes, 200);

    // Junk and huge folders are selected too, without a reason not to be.
    let mut fs = MemFs::new();
    fs.add_file(
        at("Big/cache/x.bin").to_str().unwrap(),
        1 << 40,
        "-1d",
        None,
    );
    let p = pipeline(Config::default(), fs, vec![]);
    let f = evaluate(&p, "Big/cache").await.unwrap();
    assert_whole_and_selected(&f, "Big/cache");
    assert_eq!(f.category, Category::Cache);
    assert!(f.tags.is_empty() || f.tags == ["huge"], "{:?}", f.tags);
}

/// The category is that of the settings, the size that of the whole folder.
#[tokio::test]
async fn settings_next_to_a_cache_are_saved_with_it() {
    let fs = files(&["App/prefs.json", "App/Cache/a", "App/Cache/b"]);
    let p = pipeline(Config::default(), fs, vec![]);
    let f = evaluate(&p, "App").await.unwrap();
    assert_whole_and_selected(&f, "App");
    assert_eq!(f.category, Category::AppConfig);
    let stats = f.stats.unwrap();
    assert_eq!((stats.file_count, stats.total_bytes), (3, 300));
}

#[tokio::test]
async fn a_rule_gives_category_application_and_title() {
    let fs = || files(&["App/a.bin", "App/Data/b.bin"]);
    let mut rule = finding(
        "App settings",
        file_set("App", &["**"], &["**/Cache"]),
        Category::AppConfig,
    );
    rule.notes_key = Some("rules.app.note".to_owned());
    rule.sensitivity = Sensitivity::High;
    let elsewhere = finding("Other", file_set("Other", &[], &[]), Category::GameSave);
    let p = pipeline(Config::default(), fs(), vec![elsewhere, rule]);

    // The folder of the rule, written with other case and a trailing separator.
    let typed = PathBuf::from(format!("{}/", at("App").display()));
    let f = p
        .evaluate_single(typed, &env(), CancellationToken::new())
        .await
        .unwrap();
    assert_whole_and_selected(&f, "App");
    assert_eq!(
        (f.title.as_str(), f.category),
        ("App settings", Category::AppConfig)
    );
    assert_eq!(f.sensitivity, Sensitivity::High);
    assert_eq!(f.notes_key.as_deref(), Some("rules.app.note"));

    // A folder inside it: the same data, under its own name.
    let f = evaluate(&p, "App/Data").await.unwrap();
    assert_whole_and_selected(&f, "App/Data");
    assert_eq!(
        (f.title.as_str(), f.category),
        ("Data", Category::AppConfig)
    );
    assert_eq!(f.sensitivity, Sensitivity::High);
}

/// The built-in rules run as well, over the given environment.
#[tokio::test]
async fn built_in_rules_are_used() {
    let ssh = "Users/user/.ssh";
    let p = ScanPipeline::new(Arc::new(Config::default()))
        .with_scanner(Arc::new(files(&[&format!("{ssh}/id_ed25519")])))
        .with_rules_registry(Arc::new(MemRegistry::new()));
    let f = evaluate(&p, ssh).await.unwrap();
    assert_whole_and_selected(&f, ssh);
    assert_eq!(f.category, Category::Credentials);
    assert!(f
        .evidence
        .iter()
        .any(|e| matches!(e.source, EvidenceSource::Rule { .. })));
}

#[tokio::test]
async fn the_global_exclusions_apply() {
    let mut config = Config::default();
    config.scan.exclude_globs = vec!["*.tmp".to_owned()];
    let p = pipeline(config, files(&["Stuff/a.bin", "Stuff/b.tmp"]), vec![]);
    let f = evaluate(&p, "Stuff").await.unwrap();
    assert_whole_and_selected(&f, "Stuff");
    // As in a scan and a backup.
    assert_eq!(f.stats.unwrap().file_count, 1);
}

#[tokio::test]
async fn what_cannot_be_read_is_an_error() {
    let p = pipeline(Config::default(), files(&["Stuff/a.bin"]), vec![]);
    let error = evaluate(&p, "Missing").await.unwrap_err();
    assert!(
        matches!(&error, EngineError::Collector(CollectorError::Io(e))
            if e.kind() == std::io::ErrorKind::NotFound),
        "{error:?}"
    );
    let error = evaluate(&p, "Stuff/a.bin").await.unwrap_err();
    assert!(matches!(
        error,
        EngineError::Collector(CollectorError::Io(_))
    ));

    let cancel = CancellationToken::new();
    cancel.cancel();
    let result = p.evaluate_single(at("Stuff"), &env(), cancel).await;
    assert!(matches!(result, Err(EngineError::Cancelled)), "{result:?}");
}

/// Agrees to everything and counts the questions.
#[derive(Default)]
struct Yes(AtomicUsize);

#[async_trait]
impl CloudConfirmation for Yes {
    async fn confirm(&self, _: &RequestPreview) -> bool {
        self.0.fetch_add(1, Ordering::Relaxed);
        true
    }
}

fn mock() -> MockClassifier {
    MockClassifier::new().with_response(
        PathTemplate::from_path(&at("Stuff"), &env()),
        Classification {
            id: String::new(),
            category: Category::AppData,
            app_guess: Some("Foo App".to_owned()),
            importance: 0.7,
            confidence: 0.9,
            reason: "Data of Foo.".to_owned(),
            suggested_include: vec!["*.bin".to_owned()],
            suggested_exclude: vec!["logs/**".to_owned()],
            from_cache: false,
        },
    )
}

/// Evaluates an unknown folder with `mock` in the mode `mode`; returns the
/// finding and the number of questions.
async fn with_llm(mock: &Arc<MockClassifier>, mode: LlmMode, confirm: bool) -> (Finding, usize) {
    let dir: TempDir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let hook = Arc::new(Yes::default());
    let mut config = Config::default();
    config.llm.mode = mode;
    config.llm.confirm_cloud_each_scan = confirm;
    let p = pipeline(config, files(&["Stuff/a.bin", "Stuff/b.bin"]), vec![])
        .with_classifier(mock.clone())
        .with_cloud_confirmation(hook.clone())
        .with_data_dir(dir.path().to_path_buf());
    let f = evaluate(&p, "Stuff").await.unwrap();
    assert_whole_and_selected(&f, "Stuff");
    (f, hook.0.load(Ordering::Relaxed))
}

#[tokio::test]
async fn a_local_llm_names_an_unknown_folder() {
    let local = Arc::new(mock());
    let (f, _) = with_llm(&local, LlmMode::Local, true).await;
    assert_eq!(f.category, Category::AppData);
    assert_eq!(local.call_count(), 1);

    let off = Arc::new(mock());
    let (f, _) = with_llm(&off, LlmMode::Off, true).await;
    assert_eq!(f.category, Category::Unknown);
    assert_eq!(off.call_count(), 0);
}

/// A cloud that needs a consent gets nothing and nobody is asked; one the
/// user allowed without questions is used.
#[tokio::test]
async fn the_cloud_is_never_asked_about() {
    let cloud = Arc::new(mock().with_local(false));
    let (f, questions) = with_llm(&cloud, LlmMode::Cloud, true).await;
    assert_eq!(f.category, Category::Unknown);
    assert_eq!((cloud.call_count(), questions), (0, 0));

    let (f, questions) = with_llm(&cloud, LlmMode::Cloud, false).await;
    assert_eq!(f.category, Category::AppData);
    assert_eq!((cloud.call_count(), questions), (1, 0));
}

#[test]
fn the_evidence_has_texts() {
    for text in [
        include_str!("../../../../app/src/i18n/ru/evidence.json"),
        include_str!("../../../../app/src/i18n/en/evidence.json"),
    ] {
        let texts: serde_json::Value = serde_json::from_str(text).unwrap();
        assert!(texts["user_added"].is_string());
    }
}
