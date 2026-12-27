//! Which sources the programs in `dist/<name>/` were built from: the file `dist/<name>.build`.
//!
//! The folder has only the version in its name, and that stays the same for many commits.
//! Without the marker `--pack` could take programs of an older commit or of a failed build.
//! There are no hashes of the programs in it: signing changes them.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, ensure, Context};

/// In the marker from the start of a build until its last check.
const UNFINISHED: &str = "unfinished";
const NO_GIT: &str = "no-git";
/// After the hash.
const MODIFIED: &str = " modified";

/// State of the sources.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sources {
    /// No git, no commits, or the folder is not the root of a repository.
    NoGit,
    Commit {
        /// Full hash of `HEAD`.
        hash: String,
        /// Tracked files differ from the commit; untracked files do not count.
        modified: bool,
    },
}

impl fmt::Display for Sources {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Sources::NoGit => f.write_str(NO_GIT),
            Sources::Commit { hash, modified } => {
                write!(f, "{hash}{}", if *modified { MODIFIED } else { "" })
            }
        }
    }
}

impl Sources {
    pub fn read(root: &Path) -> Sources {
        // The prefix is empty in the root of a repository.
        let commit = git(root, &["rev-parse", "--show-prefix"])
            .filter(String::is_empty)
            .and_then(|_| git(root, &["rev-parse", "--verify", "HEAD"]));
        let Some(hash) = commit else {
            return Sources::NoGit;
        };
        // When git cannot tell, the build is not a release.
        let modified = git(root, &["status", "--porcelain", "--untracked-files=no"])
            .is_none_or(|files| !files.is_empty());
        Sources::Commit { hash, modified }
    }

    fn parse(text: &str) -> Option<Sources> {
        let text = text.trim_end();
        if text == NO_GIT {
            return Some(Sources::NoGit);
        }
        let hash = text.strip_suffix(MODIFIED).unwrap_or(text);
        let valid = hash.len() >= 40 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        valid.then(|| Sources::Commit {
            hash: hash.to_owned(),
            modified: hash.len() != text.len(),
        })
    }

    fn hash(&self) -> Option<&str> {
        match self {
            Sources::NoGit => None,
            Sources::Commit { hash, .. } => Some(hash),
        }
    }

    /// Exactly a commit, so that a release can be built from it again.
    fn is_release(&self) -> bool {
        matches!(
            self,
            Sources::Commit {
                modified: false,
                ..
            }
        )
    }
}

/// Output of git without the line end, `None` if it failed.
fn git(root: &Path, args: &[&str]) -> Option<String> {
    let mut git = Command::new("git");
    // Set in a git hook, they name another repository or index.
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        git.env_remove(name);
    }
    // `status` must not take the lock of the index: another git may be running.
    git.arg("--no-optional-locks").args(args).current_dir(root);
    let output = git.output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8(output.stdout).ok()?.trim_end().to_owned())
}

fn path(dist: &Path, name: &str) -> PathBuf {
    dist.join(format!("{name}.build"))
}

fn write(dist: &Path, name: &str, text: &str) -> anyhow::Result<()> {
    let path = path(dist, name);
    fs::create_dir_all(dist)
        .and_then(|()| fs::write(&path, format!("{text}\n")))
        .with_context(|| format!("cannot write {}", path.display()))
}

/// Marks the programs as not usable while they are built.
pub fn start(dist: &Path, name: &str) -> anyhow::Result<()> {
    write(dist, name, UNFINISHED)
}

/// Records a successful build. `before` and `after` are the sources at its start and end.
pub fn finish(dist: &Path, name: &str, before: &Sources, after: &Sources) -> anyhow::Result<()> {
    ensure!(
        before.hash() == after.hash(),
        "the commit changed during the build ({before} -> {after}), build again"
    );
    // Modified at either end is modified.
    let sources = if before.is_release() { after } else { before };
    write(dist, name, &sources.to_string())
}

/// Fails unless the programs come from a successful build of the commit in `now`. A build that
/// is not exactly a commit is accepted only for an `incomplete` zip.
pub fn check(dist: &Path, name: &str, now: &Sources, incomplete: bool) -> anyhow::Result<()> {
    let path = path(dist, name);
    let Ok(text) = fs::read_to_string(&path) else {
        bail!(
            "no {}: run `cargo xtask dist` without --pack first",
            path.display()
        );
    };
    let Some(built) = Sources::parse(&text) else {
        bail!("the last build did not succeed, run `cargo xtask dist` again");
    };
    ensure!(
        built.hash() == now.hash(),
        "the programs are built from {built}, the sources are now {now}: build again"
    );
    ensure!(
        incomplete || (built.is_release() && now.is_release()),
        "not a release: built from {built}, the sources are now {now}. A release needs a commit \
         without modified files; for a test zip add --incomplete"
    );
    Ok(())
}

#[cfg(test)]
#[path = "marker_tests.rs"]
mod tests;
