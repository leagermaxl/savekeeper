//! Tests of `evaluate_folder` (SPEC-09 T-09-11) on `MemFs`; a real git
//! repository is in `git_bundle_tests.rs`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_core::collector::ScanScope;
use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::fs::ReparseKind;
use sk_core::model::Sensitivity;
use sk_core::CancellationToken;
use sk_scan::MemFs;
use tokio::sync::mpsc::unbounded_channel;

use super::*;

fn root() -> &'static Path {
    Path::new(if cfg!(windows) { r"C:\fake" } else { "/fake" })
}

fn at(rel: &str) -> PathBuf {
    rel.split('/').fold(root().to_path_buf(), |p, c| p.join(c))
}

fn files(paths: &[&str]) -> MemFs {
    let mut fs = MemFs::new();
    for path in paths {
        fs.add_file(at(path).to_str().unwrap(), 100, "-1d", None);
    }
    fs
}

fn ctx(fs: MemFs, config: Config) -> CollectContext {
    let mut env = Environment::fake(root());
    env.drives.clear();
    CollectContext {
        env: Arc::new(env),
        config: Arc::new(config),
        scanner: Arc::new(fs),
        events: unbounded_channel().0,
        cancel: CancellationToken::new(),
        scope: ScanScope::default(),
    }
}

fn evaluate(fs: MemFs, folder: &str) -> Finding {
    let out = evaluate_folder(&at(folder), &ctx(fs, Config::default())).unwrap();
    let f = out.finding;
    // Always the whole folder, without a trace of what a scan would leave out.
    let Target::FileSet {
        root,
        resolved,
        include,
        exclude,
    } = &f.target
    else {
        panic!("{f:?}")
    };
    assert_eq!(*resolved, at(folder));
    assert_eq!(*root, out.summary.path);
    assert!(include.is_empty() && exclude.is_empty(), "{f:?}");
    assert_eq!(f.id, FindingId::for_target(&f.target));
    assert!(f.children.is_empty());
    f
}

#[test]
fn folders_outside_the_zones_are_judged_by_their_markers() {
    let f = evaluate(files(&["Stuff/a.sav", "Stuff/b.sav"]), "Stuff");
    assert_eq!(
        (f.category, f.title.as_str()),
        (Category::GameSave, "Stuff")
    );
    assert_eq!(f.evidence[0].message_key, "heuristic.save_ext");

    let f = evaluate(files(&["Stuff/a.bin", "Stuff/b.bin"]), "Stuff");
    assert_eq!(f.category, Category::Unknown);

    let f = evaluate(files(&["Stuff/logs/a.bin"]), "Stuff/logs");
    assert_eq!(f.category, Category::Cache);
}

/// Settings next to a larger cache (T-07-16): judged by the rest, saved whole.
#[test]
fn settings_next_to_a_cache_are_a_config() {
    const CACHE: u64 = 60 << 30;
    let fs = || {
        let mut fs = files(&["App/prefs.json"]);
        fs.add_file(at("App/Cache/a").to_str().unwrap(), CACHE, "-1d", None);
        fs
    };
    let f = evaluate(fs(), "App");
    assert_eq!(f.category, Category::AppConfig);
    let evidence = &f.evidence[0];
    assert_eq!(evidence.message_key, "heuristic.config_like");
    assert_eq!(evidence.message_args["files"], "1");
    assert_eq!(evidence.message_args["bytes"], "100");
    // Not `huge`: the tags are those of the rest.
    assert!(f.tags.is_empty(), "{:?}", f.tags);

    let out = evaluate_folder(&at("App"), &ctx(fs(), Config::default())).unwrap();
    assert_eq!(out.summary.file_count, 2);
    assert_eq!(out.summary.total_bytes, CACHE + 100);
}

#[test]
fn folders_of_junk_alone_stay_cache() {
    for paths in [
        ["App/Cache/a", "App/Cache/b"],
        ["App/logs/a.log", "App/logs/b.log"],
    ] {
        let f = evaluate(files(&paths), "App");
        assert_eq!(f.category, Category::Cache, "{paths:?}");
        assert_eq!(f.evidence[0].message_key, "heuristic.junk.cache_like");
        assert_eq!(f.evidence[0].message_args["files"], "2");
    }
}

/// `AppConfig` 0.6 less 0.1 for the name is below the threshold 0.6: the LLM
/// gets the summary of the rest, as in a scan.
#[test]
fn an_uncertain_rest_is_unknown_with_its_own_summary() {
    let name = "3F2504E0-4F89-11D3-9A0C-0305E82C3301";
    let fs = files(&[
        &format!("{name}/prefs.json"),
        &format!("{name}/Cache/a"),
        &format!("{name}/Cache/b"),
    ]);
    let out = evaluate_folder(&at(name), &ctx(fs, Config::default())).unwrap();
    assert_eq!(out.finding.category, Category::Unknown);
    assert_eq!(out.finding.evidence[0].message_key, "heuristic.config_like");
    assert_eq!(out.summary.file_count, 1);
    assert_eq!(out.summary.total_bytes, 100);
}

#[test]
fn a_store_package_with_saves_is_a_game_save() {
    let package = "Users/user/AppData/Local/Packages/Some.Game_1";
    let f = evaluate(files(&[&format!("{package}/SystemAppData/wgs/x")]), package);
    assert_eq!(f.category, Category::GameSave);
}

/// The whole folder is saved, so its passwords are too (P6).
#[test]
fn a_browser_profile_is_sensitive() {
    let fs = files(&[
        "App/Local Storage/leveldb/CURRENT",
        "App/IndexedDB/x/000005.ldb",
        "App/Cache/f_000001",
        "App/Network/Cookies",
        "App/config.json",
    ]);
    let f = evaluate(fs, "App");
    assert_eq!(f.category, Category::AppData);
    assert_eq!(f.sensitivity, Sensitivity::High);
    assert!(f.tags.iter().any(|t| t == "browser-credentials"));
}

#[test]
fn a_repository_is_read_unless_git_is_off() {
    let paths = ["Repo/.git/HEAD", "Repo/a.txt", "Repo/Inner/.git/HEAD"];
    // gix finds nothing on the disk: a repository that could not be read.
    let f = evaluate(files(&paths), "Repo");
    assert_eq!(f.category, Category::DevEnvironment);
    assert_eq!(f.evidence[0].message_key, "heuristic.git.failed");

    let mut config = Config::default();
    config.heuristics.enabled.git = false;
    let out = evaluate_folder(&at("Repo"), &ctx(files(&paths), config)).unwrap();
    assert_ne!(out.finding.evidence[0].message_key, "heuristic.git.failed");
}

#[test]
fn what_cannot_be_saved_is_an_error() {
    let mut fs = files(&["File.txt", "Real/a.txt"]);
    fs.add_reparse(at("Link").to_str().unwrap(), ReparseKind::Junction);
    let ctx = ctx(fs, Config::default());
    let error = |folder: &str| evaluate_folder(&at(folder), &ctx).unwrap_err();
    assert!(matches!(error("Missing"), FsError::NotFound));
    assert!(matches!(error("File.txt"), FsError::Io(_)));
    assert!(matches!(error("Link"), FsError::Io(_)));
    ctx.cancel.cancel();
    assert!(matches!(error("Real"), FsError::Cancelled));
}
