//! Git state of the source tree for `build.rs`; `tests/build_git.rs` includes this file too.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `SK_GIT_HASH` without git or outside a repository.
pub const UNKNOWN: &str = "unknown";

/// The checked out commit of a source tree.
#[derive(Debug, PartialEq, Eq)]
pub struct GitInfo {
    /// Short hash of `HEAD`, or [`UNKNOWN`].
    pub hash: String,
    /// Tracked files differ from `HEAD`.
    pub dirty: bool,
    /// Existing files (or folders) that change when `HEAD` moves. Cargo treats a missing path
    /// as always changed, so missing ones are left out.
    pub watch: Vec<PathBuf>,
}

impl GitInfo {
    /// Asks the `git` program about the tree whose top folder is `root`.
    pub fn read(root: &Path) -> Self {
        // A source archive unpacked inside some other repository is not part of it.
        let at_top = git(root, &["rev-parse", "--show-prefix"]).is_some_and(|p| p.is_empty());
        let hash = at_top
            .then(|| git(root, &["rev-parse", "--short=8", "HEAD"]))
            .flatten();
        let Some(hash) = hash else {
            return Self {
                hash: UNKNOWN.to_owned(),
                dirty: false,
                watch: Vec::new(),
            };
        };
        let status = git(root, &["status", "--porcelain", "--untracked-files=no"]);
        Self {
            hash,
            dirty: status.is_some_and(|s| !s.is_empty()),
            watch: watch(root),
        }
    }
}

/// `HEAD`, its log and its branch. `--git-path` finds them in a linked worktree as well, where
/// `.git` is a file and the branches are in the main repository.
fn watch(root: &Path) -> Vec<PathBuf> {
    let existing = |name: &str| {
        let path = root.join(git(root, &["rev-parse", "--git-path", name])?);
        path.exists().then_some(path)
    };
    let mut paths: Vec<PathBuf> = ["HEAD", "logs/HEAD"]
        .into_iter()
        .filter_map(existing)
        .collect();
    // Absent on a detached `HEAD`.
    if let Some(branch) = git(root, &["symbolic-ref", "--quiet", "HEAD"]) {
        // A packed branch has no file until its next commit: watch the folder it will appear in.
        paths.extend(existing(&branch).or_else(|| existing("refs/heads")));
    }
    paths
}

/// Trimmed output of a `git` command in `dir`; `None` if it failed or git is not installed.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        // `status` must not rewrite the index of the user's checkout.
        .arg("--no-optional-locks")
        .args(args)
        .current_dir(dir)
        // Set when cargo runs from a git hook; they may name another tree.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_PREFIX")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    Some(text.trim().to_owned())
}
