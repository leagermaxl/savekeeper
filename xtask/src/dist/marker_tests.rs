//! Tests of the build marker; git runs only in temporary repositories.

use super::*;

const NAME: &str = "SaveKeeper-0.1.0-windows-x86_64";

fn commit(digit: char, modified: bool) -> Sources {
    Sources::Commit {
        hash: digit.to_string().repeat(40),
        modified,
    }
}

/// `check` after a build from `built`; the texts of the errors for a release and a test zip.
fn after_build(built: &Sources, now: &Sources) -> [Option<String>; 2] {
    let dir = tempfile::tempdir().unwrap();
    start(dir.path(), NAME).unwrap();
    finish(dir.path(), NAME, built, built).unwrap();
    [false, true].map(|incomplete| {
        let result = check(dir.path(), NAME, now, incomplete);
        result.err().map(|e| e.to_string())
    })
}

#[test]
fn programs_of_this_commit_are_accepted() {
    let clean = commit('a', false);
    assert_eq!(after_build(&clean, &clean), [None, None]);
}

#[test]
fn programs_of_another_commit_are_refused() {
    for built in [commit('a', false), commit('a', true), Sources::NoGit] {
        for error in after_build(&built, &commit('b', false)) {
            assert!(error.unwrap().contains("build again"));
        }
    }
}

#[test]
fn modified_sources_are_only_for_a_test_zip() {
    let (clean, modified) = (commit('a', false), commit('a', true));
    let no_git = Sources::NoGit;
    for (built, now) in [
        (&modified, &clean),
        (&clean, &modified),
        (&modified, &modified),
        (&no_git, &no_git),
    ] {
        let [release, test] = after_build(built, now);
        assert!(release.unwrap().contains("--incomplete"));
        assert_eq!(test, None);
    }
}

#[test]
fn a_missing_or_unfinished_marker_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let now = commit('a', false);
    let refused = |text: &str| {
        for incomplete in [false, true] {
            let error = check(dir.path(), NAME, &now, incomplete).unwrap_err();
            assert!(error.to_string().contains(text), "{error}");
        }
    };
    refused("without --pack first");
    finish(dir.path(), NAME, &now, &now).unwrap();
    // The next build fails.
    start(dir.path(), NAME).unwrap();
    refused("did not succeed");
    fs::write(path(dir.path(), NAME), "").unwrap();
    refused("did not succeed");
}

#[test]
fn a_change_during_the_build_is_noticed() {
    let dir = tempfile::tempdir().unwrap();
    let (clean, modified) = (commit('a', false), commit('a', true));
    start(dir.path(), NAME).unwrap();
    finish(dir.path(), NAME, &clean, &commit('b', false)).unwrap_err();
    check(dir.path(), NAME, &clean, true).unwrap_err();

    for (before, after) in [(&clean, &modified), (&modified, &clean)] {
        finish(dir.path(), NAME, before, after).unwrap();
        check(dir.path(), NAME, &clean, false).unwrap_err();
    }
}

#[test]
fn the_sources_are_read_from_git() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let run = |args: &[&str]| git(root, args).unwrap();
    assert_eq!(Sources::read(root), Sources::NoGit);
    run(&["init", "--quiet"]);
    assert_eq!(Sources::read(root), Sources::NoGit, "no commits");

    fs::create_dir(root.join("sub")).unwrap();
    fs::write(root.join("sub/file"), "1").unwrap();
    run(&["add", "sub/file"]);
    run(&[
        "-c",
        "user.name=test",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--quiet",
        "--no-verify",
        "--message=test",
    ]);
    fs::write(root.join("untracked"), "").unwrap();
    let hash = run(&["rev-parse", "HEAD"]);
    let sources = |modified| Sources::Commit {
        hash: hash.clone(),
        modified,
    };
    assert_eq!(Sources::read(root), sources(false));
    assert_eq!(Sources::read(&root.join("sub")), Sources::NoGit);

    fs::write(root.join("sub/file"), "22").unwrap();
    assert_eq!(Sources::read(root), sources(true));
}
