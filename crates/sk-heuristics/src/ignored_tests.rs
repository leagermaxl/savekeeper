//! Tests of `scan.ignored_templates` (T-07-14, FR-07-10) with all built-in
//! heuristics on `MemFs`. On it gix finds nothing on the disk, so a repository
//! is a finding `heuristic.git.failed`. A rule inside an ignored folder is in
//! `sk-engine/tests/rules.rs`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_core::collector::{CollectContext, CollectOutput, PostCollector, PriorResults, ScanScope};
use sk_core::config::Config;
use sk_core::env::KnownFolder;
use sk_core::model::{Category, EvidenceSource, Finding, Sensitivity, Target};
use sk_core::CancellationToken;
use sk_scan::MemFs;
use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::collector::HeuristicsCollector;
use crate::evaluate_folder;

const MIB: u64 = 1024 * 1024;
pub(super) const APPDATA: &str = "Users/user/AppData/Roaming";

fn root() -> &'static Path {
    Path::new(if cfg!(windows) { r"C:\fake" } else { "/fake" })
}

pub(super) fn at(rel: &str) -> PathBuf {
    rel.split('/').fold(root().to_path_buf(), |p, c| p.join(c))
}

pub(super) fn env() -> Environment {
    let mut env = Environment::fake(root());
    env.drives.clear();
    // A token for `Data`, so that its templates resolve on every platform.
    env.known_folders.insert(KnownFolder::Public, at("Data"));
    env
}

pub(super) fn files(files: &[(&str, u64)]) -> MemFs {
    let mut fs = MemFs::new();
    for (path, size) in files {
        fs.add_file(
            at(path).to_str().unwrap(),
            *size,
            "2026-01-01T00:00:00Z",
            None,
        );
    }
    fs
}

pub(super) fn ctx(fs: MemFs, ignored: &[&str], extra_roots: &[&str]) -> CollectContext {
    let mut config = Config::default();
    config.scan.ignored_templates = ignored.iter().map(|s| (*s).to_owned()).collect();
    config.scan.extra_roots = extra_roots.iter().map(|r| at(r)).collect();
    CollectContext {
        env: Arc::new(env()),
        config: Arc::new(config),
        scanner: Arc::new(fs),
        events: unbounded_channel().0,
        cancel: CancellationToken::new(),
        scope: ScanScope::default(),
    }
}

/// The output of all heuristics; the paths `claimed` came from the rules.
pub(super) async fn run_claimed(ctx: &CollectContext, claimed: &[&str]) -> CollectOutput {
    let claimed: PathSet = claimed.iter().map(|p| at(p)).collect();
    let prior = PriorResults {
        findings: &[],
        claimed: &claimed,
    };
    let collector = HeuristicsCollector::new(ctx.config.heuristics.clone());
    collector.collect(ctx, &prior).await.unwrap()
}

async fn run(fs: MemFs, ignored: &[&str]) -> CollectOutput {
    run_claimed(&ctx(fs, ignored, &["Data"]), &[]).await
}

/// Heuristic id and folder or file name of every finding of the file system.
fn found(out: &CollectOutput) -> Vec<(String, String)> {
    let mut found: Vec<_> = out
        .findings
        .iter()
        .filter_map(|f| {
            let (Target::FileSet { resolved, .. } | Target::File { resolved, .. }) = &f.target
            else {
                return None;
            };
            let name = resolved.file_name().unwrap().to_str().unwrap().to_owned();
            match &f.evidence[0].source {
                EvidenceSource::Heuristic { heuristic_id } => Some((heuristic_id.clone(), name)),
                other => panic!("{other:?}"),
            }
        })
        .collect();
    found.sort();
    found
}

fn names(out: &CollectOutput) -> Vec<String> {
    found(out).into_iter().map(|(_, name)| name).collect()
}

pub(super) fn one<'a>(out: &'a CollectOutput, folder: &str) -> &'a Finding {
    let path = at(folder);
    out.findings
        .iter()
        .find(|f| matches!(&f.target, Target::FileSet { resolved, .. } if *resolved == path))
        .unwrap_or_else(|| panic!("no finding for {folder}: {:#?}", out.findings))
}

pub(super) fn exclude_of(f: &Finding) -> &[String] {
    match &f.target {
        Target::FileSet { exclude, .. } => exclude,
        other => panic!("{other:?}"),
    }
}

/// What each heuristic finds: H-UNK a folder and a dot file, H-WEB an
/// Electron profile, H-GIT a repository, H-USR a cluster and a key file.
fn everything() -> MemFs {
    files(&[
        (&format!("{APPDATA}/Mystery/data.bin"), 100),
        (&format!("{APPDATA}/Chat/Local Storage/leveldb/CURRENT"), 10),
        (&format!("{APPDATA}/Chat/IndexedDB/x/1.ldb"), 10),
        (&format!("{APPDATA}/Chat/Session Storage/1.log"), 10),
        ("Users/user/.toolrc", 10),
        ("Data/Repo/.git/HEAD", 10),
        ("Data/Repo/a.txt", 10),
        ("Data/Docs/a.docx", 30 * MIB),
        ("Data/Keys/a.kdbx", 10),
    ])
}

#[tokio::test]
async fn no_heuristic_finds_an_ignored_folder() {
    let out = run(everything(), &[]).await;
    let all = [
        ("h-git", "Repo"),
        ("h-unk", ".toolrc"),
        ("h-unk", "Mystery"),
        ("h-usr", "Docs"),
        ("h-usr", "a.kdbx"),
        ("h-web", "Chat"),
    ];
    let all = all.map(|(id, name)| (id.to_owned(), name.to_owned()));
    assert_eq!(found(&out), all);
    assert_eq!(out.unknown_summaries.len(), 1);

    let ignored = [
        r"{APPDATA}\Mystery",
        r"{APPDATA}\Chat",
        r"{HOME}\.toolrc",
        r"{PUBLIC}\Docs",
        r"{PUBLIC}\Repo",
        r"{PUBLIC}\Keys",
    ];
    // Nothing, and nothing claimed for the collectors after it either.
    assert_eq!(run(everything(), &ignored).await, CollectOutput::default());

    // Any of them alone hides its own finding only.
    for (template, name) in ignored
        .iter()
        .zip(["Mystery", "Chat", ".toolrc", "Docs", "Repo", "a.kdbx"])
    {
        let out = run(everything(), &[template]).await;
        let rest: Vec<_> = all.iter().filter(|(_, n)| n != name).cloned().collect();
        assert_eq!(found(&out), rest, "{template}");
        assert_eq!(out.unknown_summaries.is_empty(), name == "Mystery");
    }
}

#[tokio::test]
async fn everything_inside_an_ignored_folder_is_skipped() {
    let out = run(everything(), &["{PUBLIC}", "{APPDATA}"]).await;
    assert_eq!(names(&out), [".toolrc"]);

    // Even below an extra root inside it: the list wins.
    let ctx = ctx(everything(), &["{PUBLIC}"], &["Data/Repo", "Data/Docs"]);
    let out = run_claimed(&ctx, &[]).await;
    assert_eq!(names(&out), [".toolrc", "Mystery", "Chat"]);
}

#[tokio::test]
async fn whole_names_are_compared_without_case() {
    let fs = || {
        files(&[
            (&format!("{APPDATA}/Foo/data.bin"), 100),
            (&format!("{APPDATA}/Foobar/data.bin"), 100),
        ])
    };
    assert_eq!(names(&run(fs(), &["{APPDATA}/fOO/"]).await), ["Foobar"]);
    // Not a glob.
    let out = run(fs(), &[r"{APPDATA}\Foo*"]).await;
    assert_eq!(names(&out), ["Foo", "Foobar"]);
}

/// The folder around an ignored one is judged and saved without it.
#[tokio::test]
async fn an_ignored_folder_is_left_out_of_the_folder_around_it() {
    let fs = files(&[
        // 100 bytes next to 50 MiB: kept, the share is that of the rest.
        (&format!("{APPDATA}/App/settings.json"), 100),
        (&format!("{APPDATA}/App/Big/data.bin"), 50 * MIB),
        (&format!("{APPDATA}/Mixed/data.bin"), 100),
        (&format!("{APPDATA}/Mixed/Secret/private.bin"), 100),
        // Nothing but an ignored folder.
        (&format!("{APPDATA}/Shell/Inner/data.bin"), 100),
        ("Data/Docs/a.docx", 30 * MIB),
        ("Data/Docs/Old/b.docx", 30 * MIB),
        ("Data/Docs/Old/c.kdbx", 10),
        ("Data/Repo/.git/HEAD", 10),
        ("Data/Repo/Sub/.git/HEAD", 10),
    ]);
    let ignored = [
        r"{APPDATA}\App\Big",
        r"{APPDATA}\Mixed\Secret",
        r"{APPDATA}\Shell\Inner",
        r"{PUBLIC}\Docs\Old",
        r"{PUBLIC}\Repo\Sub",
    ];
    let out = run(fs, &ignored).await;
    assert_eq!(names(&out), ["Repo", "App", "Mixed", "Docs"]);

    let app = one(&out, &format!("{APPDATA}/App"));
    assert_eq!(app.category, Category::AppConfig);
    assert_eq!(app.evidence[0].message_args["bytes"], "100");
    assert_eq!(exclude_of(app), ["Big"]);

    let mixed = one(&out, &format!("{APPDATA}/Mixed"));
    assert_eq!(mixed.category, Category::Unknown);
    assert_eq!(exclude_of(mixed), ["Secret"]);
    let [summary] = out.unknown_summaries.as_slice() else {
        panic!("{:?}", out.unknown_summaries)
    };
    assert_eq!(summary.file_count, 1);
    assert!(!format!("{summary:?}").contains("Secret"), "{summary:?}");

    let docs = one(&out, "Data/Docs");
    assert_eq!(exclude_of(docs), ["Old"]);
    assert_eq!(docs.evidence[0].message_args["files"], "1");
    assert!(!docs.tags.iter().any(|t| t == "credentials-inside"));

    assert_eq!(exclude_of(one(&out, "Data/Repo")), ["Sub"]);
}

/// The rest next to a folder of a rule is still measured (§5): the ignored
/// folder counts neither as covered nor as the rest.
#[tokio::test]
async fn claimed_parts_are_measured_without_the_ignored_ones() {
    let run = |rest: u64| async move {
        let fs = files(&[
            (&format!("{APPDATA}/App/notes.bin"), rest),
            (&format!("{APPDATA}/App/Rule/a.bin"), 1000),
            (&format!("{APPDATA}/App/Big/data.bin"), 50 * MIB),
        ]);
        let ctx = ctx(fs, &[r"{APPDATA}\App\Big"], &[]);
        run_claimed(&ctx, &[&format!("{APPDATA}/App/Rule")]).await
    };
    assert_eq!(names(&run(10).await), Vec::<String>::new());
    let out = run(500).await;
    let app = one(&out, &format!("{APPDATA}/App"));
    assert_eq!(exclude_of(app), ["Big", "Rule"]);
}

#[tokio::test]
async fn bad_templates_are_reported_and_ignore_nothing() {
    let bad = [
        "",
        r"\",
        r"{NOPE}\x",
        r"{APPDATA}\..",
        "Mystery",
        "{APPDATA",
    ];
    let mut ignored = bad.to_vec();
    ignored.push(r"{APPDATA}\Chat");
    let out = run(everything(), &ignored).await;
    assert_eq!(
        names(&out),
        ["Repo", ".toolrc", "Mystery", "Docs", "a.kdbx"]
    );
    // The last issue is about the repository, which is not on the disk.
    let bad_issues = &out.issues[..bad.len()];
    let issues: Vec<_> = bad_issues
        .iter()
        .map(|i| (i.severity, i.message_key.as_str(), i.path.as_deref()))
        .collect();
    let expected = bad.map(|t| (IssueSeverity::Warning, ISSUE_BAD_TEMPLATE, Some(t)));
    assert_eq!(issues, expected);
    let errors: Vec<_> = bad_issues
        .iter()
        .map(|i| i.message_args["error"].as_str())
        .collect();
    assert_eq!(errors[0], "empty path template");
    assert_eq!(errors[4], "not an absolute path");
}

/// Ignored state folders of a Store package count as missing.
#[tokio::test]
async fn ignored_folders_do_not_decide_a_store_package() {
    const WGS: &str = "SystemAppData/wgs/x";
    const STATE: &str = "LocalState/a.bin";
    let package = "Users/user/AppData/Local/Packages/Some.App_1";
    let run = |paths: &'static [&'static str], ignored: &'static str| async move {
        let paths: Vec<String> = paths.iter().map(|p| format!("{package}/{p}")).collect();
        let sized: Vec<(&str, u64)> = paths.iter().map(|p| (p.as_str(), 100)).collect();
        let template = format!(r"{{LOCALAPPDATA}}\Packages\Some.App_1\{ignored}");
        run(files(&sized), &[&template]).await
    };

    for ignored in [
        r"SystemAppData\wgs",
        "SystemAppData",
        r"SystemAppData\wgs\x",
    ] {
        let out = run(&[WGS, STATE], ignored).await;
        let f = one(&out, package);
        assert_eq!(f.category, Category::Unknown, "{ignored}");
        assert_eq!(f.evidence[0].message_key, "heuristic.uwp_package");
        assert_eq!(out.unknown_summaries.len(), 1);
        assert_eq!(out.unknown_summaries[0].file_count, 1);
    }
    // The saves stay when another folder is ignored.
    let out = run(&[WGS, STATE], "LocalState").await;
    assert_eq!(one(&out, package).category, Category::GameSave);

    let only: [(&'static [&'static str], &'static str); 4] = [
        (&[WGS], r"SystemAppData\wgs"),
        (&[STATE], "LocalState"),
        (&[STATE, "LocalCache/b.bin"], "LocalState"),
        (
            &["LocalState/Inner/a.bin", "LocalCache/b.bin"],
            r"LocalState\Inner",
        ),
    ];
    for (paths, ignored) in only {
        let out = run(paths, ignored).await;
        assert!(out.findings.is_empty(), "{paths:?}: {:?}", out.findings);
        assert!(out.unknown_summaries.is_empty(), "{paths:?}");
    }
}

/// Ignored folders make neither a profile nor its credentials (§4.6).
#[tokio::test]
async fn ignored_folders_do_not_decide_a_web_profile() {
    let chat = format!("{APPDATA}/Chat");
    let fs = || {
        files(&[
            (&format!("{chat}/Local Storage/leveldb/CURRENT"), 10),
            (&format!("{chat}/IndexedDB/x/1.ldb"), 10),
            (&format!("{chat}/Session Storage/1.log"), 10),
            (&format!("{chat}/Network/Cookies"), 10),
        ])
    };
    let has_credentials = |f: &Finding| {
        let tag = f.tags.iter().any(|t| t == "browser-credentials");
        assert_eq!(tag, f.sensitivity == Sensitivity::High);
        assert_eq!(tag, f.notes_key.is_some());
        tag
    };
    assert!(has_credentials(one(&run(fs(), &[]).await, &chat)));
    for ignored in [r"{APPDATA}\Chat\Network", r"{APPDATA}\Chat\Network\Cookies"] {
        let out = run(fs(), &[ignored]).await;
        assert_eq!(found(&out), [("h-web".to_owned(), "Chat".to_owned())]);
        assert!(!has_credentials(one(&out, &chat)), "{ignored}");
    }
    // Two of the three folders of an Electron app are not enough.
    let out = run(fs(), &[r"{APPDATA}\Chat\IndexedDB"]).await;
    assert_eq!(found(&out), [("h-unk".to_owned(), "Chat".to_owned())]);
}

/// A template of a folder that this PC does not have is not a mistake.
#[test]
fn templates_without_a_value_are_silent() {
    let templates = [
        r"{ONEDRIVE}\x",
        r"{STEAM}\x",
        r"{DRIVE:Q}\x",
        r"{PACKAGE:Some.App}\LocalState",
        r"{GAME_DIR}\x",
        r"{APPDATA}\{STEAM_USERID}",
    ]
    .map(str::to_owned);
    let (paths, issues) = ignored_paths(&templates, &env());
    assert!(
        paths.is_empty() && issues.is_empty(),
        "{paths:?} {issues:?}"
    );
}

/// The template of a Store package folder, as the UI writes it.
#[test]
fn store_packages_are_resolved() {
    let mut env = env();
    let pfn = "Some.App_abcdefghjkmnp";
    env.store_packages.push(pfn.to_owned());
    let package = at("Users/user/AppData/Local/Packages").join(pfn);
    let template = PathTemplate::from_path(&package, &env);
    assert_eq!(template.as_str(), "{PACKAGE:Some.App}");
    let (paths, issues) = ignored_paths(&[template.as_str().to_owned()], &env);
    assert!(paths.contains(&package) && issues.is_empty());
}

/// The user chose the folder (SPEC-01 §4.4, SPEC-11 §4.13).
#[test]
fn a_folder_added_by_hand_is_evaluated() {
    let folder = at(&format!("{APPDATA}/Mystery"));
    let evaluate =
        |ignored: &[&str]| evaluate_folder(&folder, &ctx(everything(), ignored, &[])).unwrap();
    let out = evaluate(&[r"{APPDATA}\Mystery", "{APPDATA"]);
    assert_eq!(out, evaluate(&[]));
    assert_eq!(out.summary.file_count, 1);
}
