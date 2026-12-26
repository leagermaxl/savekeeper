//! Settings next to a cache (SPEC-07 §4.5, "Уточнение (T-07-16)"): a cache that
//! outweighs a small `prefs.json` makes the whole folder `Cache` by the
//! `CacheLike` marker (row 2). Before that verdict is accepted, the *rest* of
//! the folder, without its direct subfolders that are junk by name, is
//! summarized and classified on its own.
//!
//! Only folders caught by row 2 that have such subfolders and something next to
//! them are walked a second time, and that walk skips the caches (NFR-07-01).

use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;

use sk_core::fs::{
    DirEntryInfo, EntryMeta, Exclusion, FsError, FsScanner, PathFilter, Readability, WalkControl,
    WalkOptions, WalkStats,
};
use sk_core::model::{Category, FolderSummary};
use sk_core::path::PathSet;
use sk_core::CancellationToken;
use sk_scan::{summarize, SummaryOptions};
use time::OffsetDateTime;

use crate::classify::classify_by_markers_with;
use crate::finding::file_name;
use crate::heuristic::HeuristicContext;
use crate::junk::REASON_CACHE_LIKE;
use crate::junk_exclude::is_junk_by_name;
use crate::unk_zones::is_dir;
use crate::verdict::MarkerVerdict;

/// The verdict and the summary of the rest of `root`, whose own verdict is
/// `verdict`; `None` when that one stays: it is not row 2 of §4.5, nothing but
/// junk and claimed paths is inside, or the rest is `Cache`, `Reinstallable`
/// or `Unknown` too.
///
/// `claimed` paths under `root` belong to other findings, so they are not part
/// of the rest. A rest that cannot be read keeps the verdict; the only error
/// is [`FsError::Cancelled`].
pub(crate) fn rest_verdict(
    hctx: &HeuristicContext<'_>,
    root: &Path,
    verdict: &MarkerVerdict,
    claimed: &PathSet,
    opts: &SummaryOptions,
    now: OffsetDateTime,
) -> Result<Option<(MarkerVerdict, FolderSummary)>, FsError> {
    // A cache name (row 1) is more confident than row 2 and has its own reason.
    if verdict.reason_key != REASON_CACHE_LIKE {
        return Ok(None);
    }
    let Ok(entries) = hctx.scanner.read_dir(root) else {
        return Ok(None);
    };
    let names: Vec<String> = entries.iter().map(|e| file_name(&e.path)).collect();
    let junk: Vec<&Path> = entries
        .iter()
        .filter(|e| is_dir(&e.meta) && is_junk_by_name(&e.path, &names, hctx.env))
        .map(|e| e.path.as_path())
        .collect();
    if junk.is_empty() {
        return Ok(None);
    }
    let mut skip = PathSet::new();
    for path in junk.into_iter().chain(claimed.descendants(root)) {
        skip.insert(path);
    }
    if entries.iter().all(|e| skip.covers(&e.path)) {
        return Ok(None);
    }
    let scanner = Without::new(hctx.scanner, skip);
    let rest = match summarize(&scanner, root, hctx.env, opts, hctx.cancel) {
        Ok(rest) => rest,
        Err(FsError::Cancelled) => return Err(FsError::Cancelled),
        Err(_) => return Ok(None),
    };
    let verdict = classify_by_markers_with(&rest, hctx.env, &hctx.cfg.thresholds, now);
    let junk = matches!(
        verdict.category,
        Category::Cache | Category::Reinstallable | Category::Unknown
    );
    Ok((!junk).then_some((verdict, rest)))
}

/// The summary of `path` without the ignored folders in it (FR-07-10): they
/// neither decide its category nor reach the LLM.
pub(crate) fn summarize_unignored(
    hctx: &HeuristicContext<'_>,
    path: &Path,
    opts: &SummaryOptions,
) -> Result<FolderSummary, FsError> {
    if !hctx.ignored.has_descendant(path) {
        return summarize(hctx.scanner, path, hctx.env, opts, hctx.cancel);
    }
    let skip = hctx.ignored.descendants(path).into_iter().collect();
    let scanner = Without::new(hctx.scanner, skip);
    summarize(&scanner, path, hctx.env, opts, hctx.cancel)
}

/// [`summarize_unignored`] for deciding what is left next to an ignored folder:
/// then the depth is not limited, so that no files in the summary and no
/// `truncated` prove that there are none. Without ignored folders in `path` it
/// is the usual summary.
pub(crate) fn summarize_left(
    hctx: &HeuristicContext<'_>,
    path: &Path,
    opts: &SummaryOptions,
) -> Result<FolderSummary, FsError> {
    let mut opts = opts.clone();
    if hctx.ignored.has_descendant(path) {
        opts.max_depth = u32::MAX;
    }
    summarize_unignored(hctx, path, &opts)
}

/// A scanner whose walks do not enter the folders of `skip`.
struct Without<'a> {
    inner: &'a dyn FsScanner,
    skip: Arc<PathSet>,
}

impl<'a> Without<'a> {
    /// `inner` without the folders of `skip`.
    fn new(inner: &'a dyn FsScanner, skip: PathSet) -> Self {
        Self {
            inner,
            skip: Arc::new(skip),
        }
    }
}

impl FsScanner for Without<'_> {
    fn metadata(&self, path: &Path) -> Result<EntryMeta, FsError> {
        self.inner.metadata(path)
    }

    fn exists(&self, path: &Path) -> bool {
        self.inner.exists(path)
    }

    fn read_dir(&self, path: &Path) -> Result<Vec<DirEntryInfo>, FsError> {
        self.inner.read_dir(path)
    }

    fn walk(
        &self,
        root: &Path,
        opts: &WalkOptions,
        visit: &mut dyn FnMut(&DirEntryInfo) -> WalkControl,
        cancel: &CancellationToken,
    ) -> Result<WalkStats, FsError> {
        let mut opts = opts.clone();
        opts.excludes = Arc::new(SkipPaths {
            inner: opts.excludes,
            skip: Arc::clone(&self.skip),
        });
        self.inner.walk(root, &opts, visit, cancel)
    }

    fn read_head(&self, path: &Path, max: usize) -> Result<Vec<u8>, FsError> {
        self.inner.read_head(path, max)
    }

    fn read_small(&self, path: &Path, max: usize) -> Result<Vec<u8>, FsError> {
        self.inner.read_small(path, max)
    }

    fn probe_readable(&self, path: &Path) -> Readability {
        self.inner.probe_readable(path)
    }
}

/// The exclusions of a walk plus the paths of `skip`.
#[derive(Debug)]
struct SkipPaths {
    inner: Arc<dyn PathFilter>,
    skip: Arc<PathSet>,
}

impl PathFilter for SkipPaths {
    fn check(&self, abs: &Path, name: &OsStr, is_dir: bool) -> Exclusion {
        if self.skip.contains(abs) {
            return Exclusion::Exclude;
        }
        self.inner.check(abs, name, is_dir)
    }
}
