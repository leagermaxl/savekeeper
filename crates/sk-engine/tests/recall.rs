//! Recall of the whole pipeline on the fixture profiles against
//! `fixtures/expected/*.findings.yaml` (SPEC-12 §4.3, §8).
//!
//! Every expected finding must be reported, except the entries with a
//! `known_gap`, which must still be missing (a closed gap fails the test until
//! the key is removed). Findings nobody expected are only printed (`cargo test -p sk-engine --test recall -- --nocapture`). The LLM
//! is off, the manifest is the 20-game excerpt, nothing uses the network or
//! the registry of this machine.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::sync::Arc;

use sk_core::config::Config;
use sk_core::model::{Finding, ScanReport, Target};
use sk_core::registry::MemRegistry;
use sk_core::CancellationToken;
use sk_engine::{ScanOptions, ScanPipeline};
use sk_system::SystemCollector;
use sk_testkit::{expected_findings, materialize_profile, ExpectedFinding};
use tempfile::TempDir;
use tokio::sync::mpsc::unbounded_channel;

const MINI: &str = include_str!("../../../fixtures/samples/ludusavi/manifest-mini.yaml");

/// A temporary folder on the drive of the build output.
fn tmp() -> TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

/// Scans the profile `name` with every built-in collector on `RealFs`.
async fn scan(name: &str) -> ScanReport {
    let profile = tmp();
    let mut env = materialize_profile(name, profile.path()).unwrap();
    // The fake `C:` is the profile root, not the drive of this machine.
    env.drives.clear();
    let mut config = Config::default();
    config.games.auto_update = false;
    config.scan.extra_roots = vec![profile.path().to_path_buf()];
    let data = tmp();
    let cache = data.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("ludusavi-manifest.yaml"), MINI).unwrap();

    ScanPipeline::new(Arc::new(config))
        .with_environment(env)
        .with_rules_registry(Arc::new(MemRegistry::new()))
        .with_games_registry(Arc::new(MemRegistry::new()))
        .with_system_registry(Arc::new(MemRegistry::new()))
        .with_collector(Arc::new(SystemCollector::with_exporters(Vec::new())))
        .with_data_dir(data.path().to_path_buf())
        .with_network(false)
        .run(
            ScanOptions::default(),
            unbounded_channel().0,
            CancellationToken::new(),
        )
        .await
        .unwrap()
}

fn template(finding: &Finding) -> String {
    match &finding.target {
        Target::FileSet { root, .. } => root.as_str().to_owned(),
        Target::File { path, .. } => path.as_str().to_owned(),
        other => format!("{other:?}"),
    }
}

fn describe(finding: &Finding) -> String {
    let app = finding.app.as_ref().map_or("-", |a| a.id.as_str());
    format!("{} | {:?} | {app}", template(finding), finding.category)
}

/// Scans `name`, prints the recall and the unexpected findings, and requires
/// everything but the known gaps to be found.
async fn check(name: &str) -> ScanReport {
    let expected = expected_findings(name);
    assert!(!expected.is_empty());
    let report = scan(name).await;
    let found = |e: &ExpectedFinding| report.findings.iter().any(|f| e.matches(f));
    let (gaps, required): (Vec<_>, Vec<_>) = expected.iter().partition(|e| e.known_gap.is_some());
    let missing: Vec<_> = required.iter().filter(|e| !found(e)).collect();
    let closed: Vec<_> = gaps.iter().filter(|e| found(e)).collect();
    let extra: Vec<String> = report
        .findings
        .iter()
        .filter(|f| !expected.iter().any(|e| e.matches(f)))
        .map(describe)
        .collect();
    println!(
        "{name}: recall {}/{}, known gaps: {}; {} findings not expected:\n  {}",
        expected.iter().filter(|e| found(e)).count(),
        expected.len(),
        gaps.len(),
        extra.len(),
        extra.join("\n  ")
    );
    assert!(missing.is_empty(), "{name}: not found: {missing:#?}");
    assert!(
        closed.is_empty(),
        "{name}: found now, remove `known_gap`: {closed:#?}"
    );
    report
}

/// SPEC-12 §8: recall 100% on `gamer` and `developer`, so no known gaps there.
#[test]
fn gamer_and_developer_have_no_known_gaps() {
    for name in ["gamer", "developer"] {
        assert!(
            expected_findings(name)
                .iter()
                .all(|e| e.known_gap.is_none()),
            "{name}"
        );
    }
}

#[tokio::test]
async fn gamer_recall() {
    check("gamer").await;
}

#[tokio::test]
async fn developer_recall() {
    check("developer").await;
}

#[tokio::test]
async fn office_recall() {
    check("office").await;
}

/// Besides the expected findings, each of the 200 unknown AppData folders is
/// reported exactly once (SPEC-07 FR-07-02).
#[tokio::test]
async fn messy_recall() {
    let report = check("messy").await;
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for finding in &report.findings {
        *counts.entry(template(finding)).or_default() += 1;
    }
    let groups = [
        (r"{APPDATA}\Handy Tool ", 3, "", 30),
        (r"{APPDATA}\Редактор схем ", 2, "", 20),
        (r"{LOCALAPPDATA}\DataVault", 2, "", 40),
        (r"{LOCALAPPDATA}\Portable App ", 2, "", 20),
        (r"{LOCALAPPDATA}\Media Player ", 2, "", 30),
        (r"{LOCALAPPDATA}\Service Agent ", 2, "", 20),
        (r"{LOCALLOW}\Indie Studio ", 2, r"\Tiny Quest", 20),
        (r"{APPDATA}\Заметки ", 2, "", 20),
    ];
    assert_eq!(groups.iter().map(|g| g.3).sum::<usize>(), 200);
    for (prefix, width, suffix, folders) in groups {
        for i in 1..=folders {
            let path = format!("{prefix}{i:0width$}{suffix}");
            assert_eq!(counts.get(&path), Some(&1), "{path}");
        }
    }
}
