//! A single heuristic and what it sees and returns (SPEC-07 §4.1).

use std::path::PathBuf;
use std::sync::Arc;

use sk_core::config::HeuristicsConfig;
use sk_core::env::Environment;
use sk_core::fs::FsScanner;
use sk_core::model::{Finding, FolderSummary, ScanIssue};
use sk_core::path::PathSet;
use sk_core::CancellationToken;
use sk_scan::ExcludeSet;

use crate::walk::RootsWalkCache;

/// One heuristic of the collector: `h-unk`, `h-usr`, `h-git`, `h-junk` or
/// `h-web`. Internal to the collector; public for tests.
pub trait Heuristic: Send + Sync {
    /// Stable identifier: "h-unk", "h-usr", "h-git", "h-junk", "h-web".
    fn id(&self) -> &'static str;

    /// Looks for findings. Synchronous: the collector calls it on a blocking
    /// thread (`spawn_blocking`). On cancellation it returns what it has so far.
    fn run(&self, hctx: &HeuristicContext<'_>) -> HeuristicOutput;
}

/// Everything a heuristic may use.
pub struct HeuristicContext<'a> {
    /// Known folders, drives, launchers, installed programs.
    pub env: &'a Environment,
    /// File system access (SPEC-03 §4.1).
    pub scanner: &'a dyn FsScanner,
    /// Global exclusions of the scan (SPEC-03 §4.5): the built-in ones plus
    /// `scan.exclude_globs`, or only the built-in ones if the globs are broken.
    pub excludes: &'a Arc<ExcludeSet>,
    /// Paths claimed by the collectors and by the heuristics that ran before.
    /// The folders of `ignored` are in it from the start.
    pub claimed: &'a PathSet,
    /// Folders of `scan.ignored_templates` (FR-07-10): their contents are left
    /// out of the summaries of the folders around them.
    pub ignored: &'a PathSet,
    /// Findings of the collectors and of the heuristics that ran before.
    pub prior: &'a [Finding],
    /// Configuration of the heuristics (SPEC-07 §4.9).
    pub cfg: &'a HeuristicsConfig,
    /// Cancellation of the scan.
    pub cancel: &'a CancellationToken,
    /// Progress `(done, current)`: how many files and folders this heuristic
    /// has checked so far (a candidate of H-UNK or H-WEB is one folder), never
    /// less than before, and the folder being read now as a path template.
    /// The collector adds up the numbers of the heuristics.
    pub progress: &'a dyn Fn(u64, Option<&str>),
    /// The walk of the roots shared by H-GIT and H-USR (SPEC-07 §4.3.1),
    /// done once per scan by the first heuristic that needs it.
    pub roots_walk: &'a RootsWalkCache,
}

/// What a heuristic found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeuristicOutput {
    /// Findings.
    pub findings: Vec<Finding>,
    /// Summaries of the `Unknown` findings, for the LLM (SPEC-08).
    pub unknown: Vec<FolderSummary>,
    /// Paths explained by this heuristic, so that the next ones skip them.
    pub claimed: Vec<PathBuf>,
    /// Problems and notes.
    pub issues: Vec<ScanIssue>,
}
