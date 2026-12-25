//! The preview of the settings screen (SPEC-08 T-08-17) equals the request
//! body of the `Classify` phase, sent to an Ollama emulation on 127.0.0.1.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};
use sk_core::collector::{CollectContext, CollectOutput, PostCollector, PriorResults};
use sk_core::env::KnownFolder;
use sk_core::error::CollectorError;
use sk_core::model::{
    Category, Evidence, EvidenceSource, Finding, FindingId, FolderSummary, Sensitivity, Target,
};
use sk_core::registry::MemRegistry;
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;
use sk_scan::MemFs;
use sk_system::SystemCollector;
use time::OffsetDateTime;
use tokio::sync::mpsc::unbounded_channel;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::{ScanOptions, ScanPipeline};

fn env() -> Environment {
    let mut env = Environment::fake(Path::new(if cfg!(windows) { r"C:\fake" } else { "/fake" }));
    // No scan of the drives of this machine.
    env.drives.clear();
    env
}

fn app_data(name: &str) -> PathBuf {
    env().known_folder(KnownFolder::AppData).unwrap().join(name)
}

fn unknown(name: &str) -> Finding {
    let resolved = app_data(name);
    let target = Target::FileSet {
        root: PathTemplate::from_path(&resolved, &env()),
        resolved,
        include: vec![],
        exclude: vec![],
    };
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::Unknown,
        app: None,
        title: name.to_owned(),
        evidence: vec![Evidence {
            source: EvidenceSource::User,
            message_key: "evidence.test".to_owned(),
            message_args: Default::default(),
            confidence: 0.1,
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

fn summary(name: &str, sample: &str) -> FolderSummary {
    FolderSummary {
        path: PathTemplate::from_path(&app_data(name), &env()),
        total_bytes: 4096,
        file_count: 2,
        dir_count: 0,
        max_depth: 0,
        newest_mtime: Some(OffsetDateTime::now_utc()),
        oldest_mtime: None,
        ext_histogram: vec![],
        sample_names: vec![sample.to_owned()],
        top_children: vec![],
        markers: vec![],
        truncated: false,
    }
}

/// Folders not in the order of their paths. The name of the fake user in
/// `App0` keeps it from being sent.
const FOLDERS: [(&str, &str); 6] = [
    ("App4", "settings.ini"),
    ("App2", "settings.ini"),
    ("App5", "settings.ini"),
    ("App0", "user notes.txt"),
    ("App1", "settings.ini"),
    ("App3", "settings.ini"),
];

/// Replaces the heuristics with [`FOLDERS`].
struct Unknowns;

#[async_trait]
impl PostCollector for Unknowns {
    fn id(&self) -> &'static str {
        "heuristics"
    }
    async fn collect(
        &self,
        _: &CollectContext,
        _: &PriorResults<'_>,
    ) -> Result<CollectOutput, CollectorError> {
        Ok(CollectOutput {
            findings: FOLDERS.iter().map(|(name, _)| unknown(name)).collect(),
            unknown_summaries: FOLDERS.iter().map(|(n, s)| summary(n, s)).collect(),
            ..CollectOutput::default()
        })
    }
}

fn mem_fs() -> MemFs {
    let mut fs = MemFs::new();
    for (name, _) in FOLDERS {
        let file = app_data(name).join("settings.ini");
        let text = format!("name={name}\npassword=hunter2\n");
        fs.add_file(
            file.to_str().unwrap(),
            text.len() as u64,
            "2026-10-01T00:00:00Z",
            Some(text.as_bytes()),
        );
    }
    fs
}

async fn scan(config: &Config, mode: LlmMode) -> ScanReport {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
    std::fs::create_dir_all(&base).unwrap();
    let dir = tempfile::tempdir_in(&base).unwrap();
    let mut pipeline = ScanPipeline::new(Arc::new(config.clone()))
        .with_environment(env())
        .with_scanner(Arc::new(mem_fs()))
        .with_rules_registry(Arc::new(MemRegistry::new()))
        .with_games_registry(Arc::new(MemRegistry::new()))
        .with_system_registry(Arc::new(MemRegistry::new()))
        .with_collector(Arc::new(SystemCollector::with_exporters(Vec::new())))
        .with_post_collector(Arc::new(Unknowns))
        .with_data_dir(dir.path().to_path_buf())
        .with_network(false);
    pipeline.rules.enabled = false;
    pipeline.games.enabled = false;
    let (tx, _rx) = unbounded_channel();
    let opts = ScanOptions {
        llm: mode,
        ..ScanOptions::default()
    };
    pipeline
        .run(opts, tx, CancellationToken::new())
        .await
        .unwrap()
}

/// [`preview_items`] in the environment and the file system of the tests.
fn shown(report: &ScanReport, config: &Config, mode: LlmMode, fs: &MemFs) -> Vec<Value> {
    preview(
        &unknown_folders(report, mode),
        &config.llm,
        mode,
        &env(),
        fs,
    )
}

/// An Ollama with the default model that refuses to classify, so that a scan
/// makes a single request.
async fn ollama() -> MockServer {
    let server = MockServer::start().await;
    let model = Config::default().llm.local.model;
    for (at, body) in [
        ("/api/version", json!({"version": "0.40.6"})),
        ("/api/tags", json!({"models": [{"name": model}]})),
    ] {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&server)
            .await;
    }
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    server
}

/// `items` of the only classification request `server` received.
async fn sent(server: &MockServer) -> Vec<Value> {
    let requests = server.received_requests().await.unwrap();
    let chats: Vec<_> = requests
        .iter()
        .filter(|r| r.url.path() == "/api/chat")
        .collect();
    assert_eq!(chats.len(), 1);
    let body: Value = chats[0].body_json().unwrap();
    let user = body["messages"][1]["content"].as_str().unwrap();
    let message: Value = serde_json::from_str(user).unwrap();
    message["items"].as_array().unwrap().clone()
}

#[tokio::test]
async fn the_preview_is_the_beginning_of_the_request() {
    for peek in [false, true] {
        let server = ollama().await;
        let mut config = Config::default();
        config.llm.local.endpoint = server.uri();
        config.llm.allow_content_peek = peek;
        let report = scan(&config, LlmMode::Local).await;
        let sent = sent(&server).await;
        assert_eq!(sent.len(), 5, "all but the blocked folder");

        let shown = shown(&report, &config, LlmMode::Local, &mem_fs());
        assert_eq!(shown, sent[..3], "peek: {peek}");
        for (item, name) in shown.iter().zip(["App1", "App2", "App3"]) {
            let folder = item["summary"]["path"].as_str().unwrap();
            assert!(folder.ends_with(name), "{folder}");
            assert_eq!(item.get("peek").is_some(), peek);
        }
        let text = Value::Array(shown).to_string();
        assert_eq!(text.contains("name=App1"), peek);
        assert!(!text.contains("hunter2"));
    }
}

#[tokio::test]
async fn peek_follows_the_destination() {
    const HERE: &str = "http://127.0.0.1:11434";
    const REMOTE: &str = "http://192.168.1.5:11434";
    let report = scan(&Config::default(), LlmMode::Off).await;
    for (mode, endpoint, local, cloud, expected) in [
        (LlmMode::Local, HERE, true, false, true),
        (LlmMode::Local, HERE, false, true, false),
        (LlmMode::Local, REMOTE, true, false, false),
        (LlmMode::Local, REMOTE, false, true, true),
        (LlmMode::Local, "not a url", true, false, false),
        (LlmMode::Cloud, HERE, true, false, false),
        (LlmMode::Cloud, HERE, false, true, true),
    ] {
        let mut config = Config::default();
        config.llm.local.endpoint = endpoint.to_owned();
        config.llm.allow_content_peek = local;
        config.llm.allow_content_peek_cloud = cloud;
        let fs = mem_fs();
        let shown = shown(&report, &config, mode, &fs);
        assert_eq!(shown.len(), 3);
        let case = format!("{mode:?} {endpoint} local: {local} cloud: {cloud}");
        assert!(
            shown.iter().all(|i| i.get("peek").is_some() == expected),
            "{case}"
        );
        let reads = if expected { 3 } else { 0 };
        assert_eq!(fs.calls().read_head, reads, "only what is shown: {case}");
    }
}

#[tokio::test]
async fn nothing_to_show_is_empty() {
    let config = Config::default();
    let mut report = scan(&config, LlmMode::Off).await;
    // Returns before the environment of this machine is read.
    assert!(preview_items(&report, &config, LlmMode::Off).is_empty());

    report.unknown_summaries.clear();
    assert!(preview_items(&report, &config, LlmMode::Local).is_empty());
}
