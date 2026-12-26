//! Tests of the roots of the shared walk (T-07-07) and of the choice of
//! drives (T-07-15, FR-07-11). The drives exist only in `MemFs`.

use std::sync::Arc;

use sk_core::collector::{CollectContext, CollectOutput, PostCollector, PriorResults, ScanScope};
use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::model::{Finding, Target};
use sk_core::path::PathSet;
use sk_core::CancellationToken;
use sk_scan::MemFs;
use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::collector::HeuristicsCollector;
use crate::walk::tests::{add, drive, env, s, Setup};
use crate::walk::RootsWalkCache;

const MIB: u64 = 1024 * 1024;

fn on(letter: char, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(drive_root(letter), |path, part| path.join(part))
}

fn usb(letter: char) -> DriveInfo {
    DriveInfo {
        bus: DriveBus::Usb,
        ..drive(letter, DriveKind::Fixed)
    }
}

/// Windows and the profile on `C:`, other drives of every sort.
fn pc() -> Environment {
    let mut env = Environment::fake(&drive_root('C'));
    env.drives = vec![
        drive('d', DriveKind::Fixed),
        drive('C', DriveKind::Fixed),
        usb('U'),
        drive('R', DriveKind::Removable),
        drive('Z', DriveKind::Network),
        drive('O', DriveKind::CdRom),
    ];
    env
}

fn select(setup: &Setup, choice: Option<&[char]>, extra: &[PathBuf]) -> Selection {
    let cache = RootsWalkCache::default();
    setup.with(&MemFs::new(), &cache, &|_, _| {}, |hctx| {
        select_roots(hctx, choice, extra)
    })
}

/// `X` for the root of the drive `X:`, else the whole path.
fn names(roots: &[PathBuf]) -> Vec<String> {
    roots
        .iter()
        .map(|r| s(r).trim_end_matches(":\\").to_owned())
        .collect()
}

/// Key and `drive` of every issue.
fn keys(issues: &[ScanIssue]) -> Vec<(&str, &str)> {
    assert!(issues
        .iter()
        .all(|i| i.severity == IssueSeverity::Warning && i.source == "heuristics"));
    issues
        .iter()
        .map(|i| (i.message_key.as_str(), i.message_args["drive"].as_str()))
        .collect()
}

#[test]
fn default_roots_are_the_internal_drives_and_the_extra_roots() {
    let mut setup = Setup::new(pc());
    let extra = [
        on('F', "Data"),
        on('D', "Projects"),
        PathBuf::from("d:\\"),
        on('U', "Photos"),
    ];
    let selection = select(&setup, None, &extra);
    assert_eq!(
        names(&selection.roots),
        ["C", "D", s(&extra[1]), s(&extra[0]), s(&extra[3])],
        "no USB, removable, network and CD drives"
    );
    assert!(selection.issues.is_empty());

    setup.cfg.usr.scan_all_fixed_drives = false;
    let selection = select(&setup, None, &extra[..2]);
    assert_eq!(
        names(&selection.roots),
        ["C", s(&extra[1]), s(&extra[0])],
        "the extra roots stay"
    );
    assert_eq!(names(&select(&setup, None, &[]).roots), ["C"]);
}

#[test]
fn the_system_drive_is_always_a_root() {
    // Windows on a USB disk.
    let mut setup = Setup::new(pc());
    setup.env.drives = vec![usb('c'), drive('D', DriveKind::Fixed)];
    assert_eq!(names(&select(&setup, None, &[]).roots), ["C", "D"]);
    assert_eq!(names(&select(&setup, Some(&[]), &[]).roots), ["C"]);

    // Missing from the list of drives.
    setup.env.drives.remove(0);
    for (choice, expected) in [
        (None, vec!["C", "D"]),
        (Some(&['D'][..]), vec!["C", "D"]),
        (Some(&['C'][..]), vec!["C"]),
    ] {
        let selection = select(&setup, choice, &[]);
        assert_eq!(names(&selection.roots), expected, "{choice:?}");
        assert!(selection.issues.is_empty(), "{choice:?}");
    }

    // No list at all: only the roots given explicitly.
    setup.env.drives.clear();
    assert!(select(&setup, None, &[]).roots.is_empty());
    assert_eq!(names(&select(&setup, Some(&[]), &[]).roots), ["C"]);

    setup
        .env
        .known_folders
        .insert(KnownFolder::WinDir, PathBuf::from(r"\\?\e:\Windows"));
    assert_eq!(names(&select(&setup, Some(&[]), &[]).roots), ["E"]);
    setup.env.known_folders.remove(&KnownFolder::WinDir);
    assert!(select(&setup, Some(&[]), &[]).roots.is_empty());
}

#[test]
fn a_choice_replaces_the_default_drives() {
    let mut setup = Setup::new(pc());
    for all_fixed in [true, false] {
        setup.cfg.usr.scan_all_fixed_drives = all_fixed;
        for (choice, expected) in [
            (&['D'][..], &["C", "D"][..]),
            (&['d', 'D', 'u', 'd'], &["C", "D", "U"]),
            (&['R'], &["C", "R"]),
            (&['z', 'O'], &["C", "O", "Z"]),
            (&['C'], &["C"]),
            (&[], &["C"]),
        ] {
            let selection = select(&setup, Some(choice), &[]);
            assert_eq!(names(&selection.roots), expected, "{choice:?}");
            assert!(selection.issues.is_empty(), "{choice:?}");
        }
    }

    // Roots on a drive that is left out stay; a drive given twice is one root.
    let extra = [on('D', "Projects"), PathBuf::from("u:\\")];
    let selection = select(&setup, Some(&['U']), &extra);
    assert_eq!(names(&selection.roots), ["C", s(&extra[0]), "U"]);
}

#[test]
fn a_missing_drive_is_reported_once() {
    let setup = Setup::new(pc());
    let selection = select(&setup, Some(&['x', 'D', 'X', 'Q', 'q']), &[]);
    assert_eq!(names(&selection.roots), ["C", "D"]);
    assert_eq!(
        keys(&selection.issues),
        [(ISSUE_DRIVE_MISSING, "Q"), (ISSUE_DRIVE_MISSING, "X")]
    );
}

#[test]
fn standard_folders_on_other_drives_do_not_vanish() {
    let mut env = pc();
    for (folder, path) in [
        (KnownFolder::Documents, on('U', "Docs")),
        (KnownFolder::Pictures, on('Z', "Pics")),
    ] {
        env.known_folders.insert(folder, path);
    }
    let docs = on('U', "Docs");
    let mut setup = Setup::new(env);

    // Left out by the program: the folder is walked, the drive is not.
    let selection = select(&setup, None, &[]);
    assert_eq!(names(&selection.roots), ["C", "D", s(&docs)]);
    assert_eq!(
        keys(&selection.issues),
        [(ISSUE_FOLDER_NOT_SEARCHED, "Z")],
        "never the network without an explicit root"
    );

    // Left out by the user: reported.
    let both = [
        (ISSUE_FOLDER_NOT_SEARCHED, "U"),
        (ISSUE_FOLDER_NOT_SEARCHED, "Z"),
    ];
    let selection = select(&setup, Some(&['D']), &[]);
    assert_eq!(names(&selection.roots), ["C", "D"]);
    assert_eq!(keys(&selection.issues), both);
    let paths: Vec<_> = selection
        .issues
        .iter()
        .map(|i| i.path.as_deref().unwrap())
        .collect();
    assert_eq!(paths, ["{DOCUMENTS}", "{PICTURES}"]);
    setup.cfg.usr.scan_all_fixed_drives = false;
    let selection = select(&setup, None, &[]);
    assert_eq!(names(&selection.roots), ["C"]);
    assert_eq!(keys(&selection.issues), both);

    // Covered by a chosen drive or an explicit root: nothing to report.
    let selection = select(&setup, Some(&['U']), &[on('Z', "Pics")]);
    assert!(selection.issues.is_empty());

    // Explained by a rule, or ignored by the user.
    let claimed: PathSet = [docs, on('Z', "Pics")].into_iter().collect();
    let cache = RootsWalkCache::default();
    let selection = setup.with(&MemFs::new(), &cache, &|_, _| {}, |hctx| {
        let hctx = HeuristicContext {
            claimed: &claimed,
            ..*hctx
        };
        select_roots(&hctx, Some(&[]), &[])
    });
    assert!(selection.issues.is_empty());
}

#[test]
fn environments_without_drive_letters_report_nothing() {
    // `/fake` outside Windows, no drives anywhere.
    let selection = select(&Setup::new(env()), None, &[]);
    assert!(selection.roots.is_empty() && selection.issues.is_empty());
}

/// A cluster of documents in `Work` and a repository in `Code` on each of `letters`.
fn drives_with_files(letters: &[char]) -> MemFs {
    let mut fs = MemFs::new();
    for &letter in letters {
        add(&mut fs, &on(letter, "SkWork/report.docx"), 30 * MIB);
        add(&mut fs, &on(letter, "SkCode/.git/HEAD"), 10);
        add(&mut fs, &on(letter, "SkCode/main.rs"), 10);
    }
    fs
}

fn context(fs: MemFs, env: Environment, scope: ScanScope) -> CollectContext {
    CollectContext {
        env: Arc::new(env),
        config: Arc::new(Config::default()),
        scanner: Arc::new(fs),
        events: unbounded_channel().0,
        cancel: CancellationToken::new(),
        scope,
    }
}

async fn collect(ctx: &CollectContext) -> CollectOutput {
    let prior = PriorResults {
        findings: &[],
        claimed: &PathSet::new(),
    };
    HeuristicsCollector::new(ctx.config.heuristics.clone())
        .collect(ctx, &prior)
        .await
        .unwrap()
}

fn has(findings: &[Finding], path: &Path) -> bool {
    findings
        .iter()
        .any(|f| matches!(&f.target, Target::FileSet { resolved, .. } if eq_ci(resolved, path)))
}

/// Letters of the drives of `drives_with_files` with both findings; every
/// drive gives either both (H-USR and H-GIT) or none.
fn searched(out: &CollectOutput, letters: &[char]) -> String {
    letters
        .iter()
        .filter(|&&letter| {
            let work = has(&out.findings, &on(letter, "SkWork"));
            let code = has(&out.findings, &on(letter, "SkCode"));
            assert_eq!(work, code, "{letter}");
            work
        })
        .collect()
}

#[tokio::test]
async fn the_choice_applies_to_user_files_and_repositories() {
    const ALL: [char; 6] = ['C', 'D', 'U', 'R', 'Z', 'O'];
    for (drives, expected) in [
        (None, "CD"),
        (Some(vec!['D']), "CD"),
        (Some(vec!['u']), "CU"),
        (Some(vec!['R']), "CR"),
        (Some(vec![]), "C"),
    ] {
        let scope = ScanScope {
            drives: drives.clone(),
            roots: Vec::new(),
        };
        let out = collect(&context(drives_with_files(&ALL), pc(), scope)).await;
        assert_eq!(searched(&out, &ALL), expected, "{drives:?}");
        let keys: Vec<_> = out.issues.iter().map(|i| &i.message_key).collect();
        assert!(
            keys.iter().all(|k| *k == "heuristic.git_failed"),
            "gix finds no repository on the disk: {keys:?}"
        );
    }
}

#[tokio::test]
async fn scope_roots_are_walked_on_a_drive_left_out() {
    let scope = ScanScope {
        drives: Some(vec!['C']),
        roots: vec![on('D', "SkWork"), on('d', "skwork"), on('D', "Missing")],
    };
    let mut ctx = context(drives_with_files(&['D']), pc(), scope);
    let mut config = Config::default();
    config.scan.extra_roots = vec![on('D', "SkWork"), on('D', "SkCode")];
    ctx.config = Arc::new(config);
    let out = collect(&ctx).await;
    assert_eq!(searched(&out, &['D']), "D");
    assert_eq!(out.findings.len(), 2, "each once: {:?}", out.findings);
}

#[tokio::test]
async fn a_drive_gone_before_the_walk_is_reported_once() {
    let scope = ScanScope {
        // `U` is in the list of drives, but not in the file system any more.
        drives: Some(vec!['D', 'U', 'X']),
        roots: vec![on('U', "")],
    };
    let out = collect(&context(drives_with_files(&['C', 'D']), pc(), scope)).await;
    assert_eq!(searched(&out, &['C', 'D']), "CD");
    let missing: Vec<_> = out
        .issues
        .iter()
        .filter(|i| i.message_key == ISSUE_DRIVE_MISSING)
        .map(|i| i.message_args["drive"].as_str())
        .collect();
    assert_eq!(missing, ["X", "U"]);

    // The drives nobody chose stay silent, as other missing roots.
    let out = collect(&context(
        drives_with_files(&['C']),
        pc(),
        ScanScope::default(),
    ))
    .await;
    assert!(out
        .issues
        .iter()
        .all(|i| i.message_key != ISSUE_DRIVE_MISSING));
}

/// The profile on a drive that is left out: `{HOME}` is still searched for
/// repositories, the AppData zones for unknown folders and Chromium profiles.
#[tokio::test]
async fn home_and_app_data_do_not_depend_on_the_choice() {
    let mut env = pc();
    let home = on('U', "Users/user");
    for (folder, rel) in [
        (KnownFolder::Home, ""),
        (KnownFolder::AppData, "AppData/Roaming"),
        (KnownFolder::LocalAppData, "AppData/Local"),
        (KnownFolder::LocalLow, "AppData/LocalLow"),
    ] {
        let path = on('U', format!("Users/user/{rel}").trim_end_matches('/'));
        env.known_folders.insert(folder, path);
    }
    let roaming = home.join("AppData").join("Roaming");
    let mut fs = MemFs::new();
    add(&mut fs, &home.join("SkRepo").join(".git").join("HEAD"), 10);
    add(&mut fs, &roaming.join("Mystery").join("data.bin"), 100);
    let electron = roaming.join("SkChat");
    for file in ["Local State", "Preferences"] {
        add(&mut fs, &electron.join(file), 100);
    }
    add(
        &mut fs,
        &electron.join("Local Storage").join("leveldb").join("1.ldb"),
        100,
    );
    let scope = ScanScope {
        drives: Some(vec!['D']),
        roots: Vec::new(),
    };
    let out = collect(&context(fs, env, scope)).await;
    for path in [home.join("SkRepo"), roaming.join("Mystery"), electron] {
        assert!(has(&out.findings, &path), "{}", path.display());
    }
}
