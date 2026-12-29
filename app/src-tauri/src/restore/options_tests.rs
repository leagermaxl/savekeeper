use serde_json::json;

use super::*;
use crate::test_backup::TestBackup;

fn manifest(titles: &[&str]) -> (tempfile::TempDir, Environment, BackupManifest) {
    let dir = tempfile::tempdir().unwrap();
    let env = Environment::fake(&dir.path().join("pc"));
    let mut backup = TestBackup::new(dir.path().join("backup"), &env);
    for (number, title) in titles.iter().enumerate() {
        backup.files(&format!("f{number}"), title, r"{HOME}\x", &[]);
    }
    backup.export("wifi", "wifi", "complete", &[]);
    let manifest = serde_json::from_value(backup.manifest).unwrap();
    (dir, env, manifest)
}

fn id(id: &str) -> FindingId {
    serde_json::from_value(json!(id)).unwrap()
}

fn on_desktop(finding: &str) -> DesktopFindingDto {
    DesktopFindingDto {
        id: id(finding),
        name: format!("Name {finding}"),
    }
}

/// The titles come from the backup.
#[test]
fn names_on_the_desktop_are_safe_and_different() {
    let long = "x".repeat(300);
    let titles = [
        "Game", "game", "Game (2)", "a: b/c", "..", " NUL. ", "", &long,
    ];
    let (_dir, _, manifest) = manifest(&titles);
    let desktop = Path::new("desktop");
    let names: Vec<String> = desktop_folders(&manifest, desktop, &HashMap::new())
        .into_iter()
        .map(|(_, folder)| {
            assert_eq!(folder.parent(), Some(&*desktop.join("SaveKeeper")));
            folder.file_name().unwrap().to_str().unwrap().to_owned()
        })
        .take(titles.len())
        .collect();
    let expected = [
        "Game",
        "game (2)",
        "Game (2) (2)",
        "a_ b_c",
        "SaveKeeper f4",
        "SaveKeeper f5",
        "SaveKeeper f6",
        &long[..MAX_NAME],
    ];
    assert_eq!(names, expected);
}

#[test]
fn only_findings_of_the_tree_can_be_excluded() {
    let (_dir, _, manifest) = manifest(&["a", "b"]);
    let selection = |excluded: &[&str]| {
        let options = RestoreOptionsDto {
            excluded: excluded.iter().map(|it| id(it)).collect(),
            ..RestoreOptionsDto::default()
        };
        options.selection(&manifest)
    };
    assert_eq!(selection(&[]), None);
    assert_eq!(selection(&["wifi", "unknown"]), None, "all of them");
    assert_eq!(selection(&["f0"]), Some([id("f1"), id("wifi")].into()));
}

#[test]
fn a_picked_folder_wins_over_the_desktop() {
    let (dir, env, manifest) = manifest(&["a", "b"]);
    let folder = dir.path().join("picked");
    let options = RestoreOptionsDto {
        strategy: RestoreStrategyDto::NewerWins,
        strategies: vec![FindingStrategyDto {
            id: id("f1"),
            strategy: RestoreStrategyDto::Rename,
        }],
        folders: vec![FindingFolderDto {
            id: id("f0"),
            folder: folder.to_str().unwrap().to_owned(),
        }],
        to_desktop: ["f0", "f1"].map(on_desktop).into(),
        ..RestoreOptionsDto::default()
    };
    let picked = options.picked().unwrap();
    let plan = options.plan_options(picked, &manifest, &env, CancellationToken::new());
    let desktop = env.known_folder(KnownFolder::Desktop).unwrap();
    let roots = [
        (id("f0"), folder),
        (id("f1"), desktop.join("SaveKeeper").join("Name f1")),
    ];
    assert_eq!(plan.alt_roots, roots.into());
    assert_eq!(plan.default_strategy, ConflictStrategy::NewerWins);
    assert_eq!(
        plan.overrides,
        [(id("f1"), ConflictStrategy::Rename)].into()
    );
}
