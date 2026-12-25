//! The git part of `build.rs` in a normal checkout, a linked worktree and outside git.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

#[path = "../build_git.rs"]
mod build_git;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use build_git::{GitInfo, UNKNOWN};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// A repository with one commit in `<temp>/main`.
fn repo() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("main");
    std::fs::create_dir(&root).unwrap();
    git(&root, &["init", "--quiet"]);
    std::fs::write(root.join("a.txt"), "one").unwrap();
    git(&root, &["add", "a.txt"]);
    git(&root, &["commit", "--quiet", "-m", "one"]);
    (temp, root)
}

fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "--short=8", "HEAD"])
}

fn mtimes(paths: &[PathBuf]) -> Vec<SystemTime> {
    let mtime = |p: &PathBuf| std::fs::metadata(p).unwrap().modified().unwrap();
    paths.iter().map(mtime).collect()
}

/// Commits in `dir` and checks that a watched path of `before` changed.
fn commit_is_noticed(dir: &Path, before: &GitInfo) {
    assert!(!before.watch.is_empty());
    let times = mtimes(&before.watch);
    // Coarse file system clocks.
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::write(dir.join("a.txt"), format!("after {}", before.hash)).unwrap();
    git(dir, &["commit", "--quiet", "-am", "two"]);
    assert_ne!(times, mtimes(&before.watch));
    let after = GitInfo::read(dir);
    assert_ne!(after.hash, before.hash);
    assert_eq!(after.hash, head(dir));
}

#[test]
fn normal_checkout() {
    let (_temp, root) = repo();
    let info = GitInfo::read(&root);
    assert_eq!(info.hash, head(&root));
    assert!(info.hash.len() >= 8);
    assert!(!info.dirty);
    commit_is_noticed(&root, &info);
}

#[test]
fn dirty_means_changed_tracked_files() {
    let (_temp, root) = repo();
    std::fs::write(root.join("untracked.txt"), "x").unwrap();
    assert!(!GitInfo::read(&root).dirty);
    std::fs::write(root.join("a.txt"), "changed").unwrap();
    assert!(GitInfo::read(&root).dirty);
    git(&root, &["add", "a.txt"]);
    assert!(GitInfo::read(&root).dirty);
}

#[test]
fn linked_worktree() {
    let (temp, root) = repo();
    let tree = temp.path().join("linked");
    let path = tree.to_str().unwrap();
    git(&root, &["worktree", "add", "--quiet", "-b", "side", path]);
    assert!(tree.join(".git").is_file());

    let info = GitInfo::read(&tree);
    assert_eq!(info.hash, head(&tree));
    assert!(!info.dirty);
    assert!(info.watch.iter().any(|p| p.ends_with("refs/heads/side")));
    commit_is_noticed(&tree, &info);
    // The main checkout did not move.
    assert_ne!(head(&root), head(&tree));
    assert_eq!(GitInfo::read(&root).hash, head(&root));
}

#[test]
fn packed_branch_and_detached_head() {
    let (_temp, root) = repo();
    git(&root, &["pack-refs", "--all"]);
    let info = GitInfo::read(&root);
    assert!(info.watch.iter().any(|p| p.ends_with("refs/heads")));
    assert!(info.watch.iter().all(|p| p.exists()), "{:?}", info.watch);
    commit_is_noticed(&root, &info);

    git(&root, &["checkout", "--quiet", "--detach"]);
    let detached = GitInfo::read(&root);
    assert_eq!(detached.hash, head(&root));
    commit_is_noticed(&root, &detached);
}

#[test]
fn without_a_repository_of_its_own() {
    let unknown = GitInfo {
        hash: UNKNOWN.to_owned(),
        dirty: false,
        watch: Vec::new(),
    };
    // Sources unpacked inside another repository.
    let (_temp, root) = repo();
    let inner = root.join("sources");
    std::fs::create_dir(&inner).unwrap();
    assert_eq!(GitInfo::read(&inner), unknown);
    // A repository without commits.
    git(&inner, &["init", "--quiet"]);
    assert_eq!(GitInfo::read(&inner), unknown);
    // `git` cannot even start there.
    assert_eq!(GitInfo::read(&root.join("missing")), unknown);
}

#[test]
fn plain_folder() {
    let temp = tempfile::tempdir().unwrap();
    assert_eq!(GitInfo::read(temp.path()).hash, UNKNOWN);
}
