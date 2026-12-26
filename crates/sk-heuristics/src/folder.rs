//! One folder chosen by the user (SPEC-01 §4.4 `evaluate_single`, SPEC-11
//! §4.13): what H-GIT, H-WEB or the markers (H-UNK) say about it, without a
//! look at anything outside it.

use std::io;
use std::path::Path;
use std::sync::Arc;

use sk_core::collector::CollectContext;
use sk_core::env::KnownFolder;
use sk_core::fs::FsError;
use sk_core::model::{Category, Finding, FindingId, FolderSummary, Target};
use sk_core::path::{eq_ci, PathSet};
use sk_core::template::PathTemplate;
use sk_scan::{summarize, ExcludeSet, SummaryOptions};
use time::OffsetDateTime;

use crate::classify::classify_by_markers_with;
use crate::finding::{file_name, is_opaque_name, make_finding};
use crate::git_finding::TAG_BUNDLE_AVAILABLE;
use crate::heuristic::HeuristicContext;
use crate::unk::{package_verdict, HEURISTIC_ID, OPAQUE_PENALTY, PACKAGES};
use crate::unk_rest::rest_verdict;
use crate::walk::RootsWalkCache;
use crate::{git, web};

#[cfg(test)]
#[path = "folder_tests.rs"]
mod tests;

/// What the heuristics say about one folder ([`evaluate_folder`]).
#[derive(Debug, Clone, PartialEq)]
pub struct FolderEvaluation {
    /// The folder as a `FileSet` without globs, so everything in it is
    /// saved; category, title, application, tags and evidence as in a scan.
    pub finding: Finding,
    /// Its summary, for the LLM if the finding is `Unknown` (FR-07-08); that
    /// of the rest (§4.5) if the rest was judged and is below the threshold.
    pub summary: FolderSummary,
}

/// Evaluates the folder `path` alone, wherever it lies: as a git repository
/// (§4.4), as an Electron or Chromium profile (§4.6), else by its markers
/// (§4.7), or as a Store package (§4.2.3); H-GIT and H-WEB only if they are
/// switched on in `ctx.config.heuristics`.
///
/// The zones, the age of `{PROGRAMDATA}` folders and `scan.ignored_templates`
/// do not matter, since the user chose the folder. An empty folder is a
/// `Cache` finding. Blocking: call it with `spawn_blocking`.
///
/// Errors: the folder cannot be read, is not a folder or is a link (a link is
/// never followed, so nothing in it would be saved); [`FsError::Cancelled`].
pub fn evaluate_folder(path: &Path, ctx: &CollectContext) -> Result<FolderEvaluation, FsError> {
    let (env, scanner) = (&*ctx.env, &*ctx.scanner);
    if !crate::unk_zones::is_dir(&scanner.metadata(path)?) {
        return Err(FsError::Io(io::Error::new(
            io::ErrorKind::NotADirectory,
            "not a folder, or a link to one",
        )));
    }
    // Broken user globs are reported by the scan.
    let excludes = Arc::new(
        ExcludeSet::with_user(env, &ctx.config.scan.exclude_globs)
            .unwrap_or_else(|_| ExcludeSet::builtin(env)),
    );
    let opts = SummaryOptions::new(Arc::clone(&excludes));
    let summary = summarize(scanner, path, env, &opts, &ctx.cancel)?;

    let cfg = &ctx.config.heuristics;
    let hctx = HeuristicContext {
        env,
        scanner,
        excludes: &excludes,
        claimed: &PathSet::new(),
        ignored: &PathSet::new(),
        prior: &[],
        cfg,
        cancel: &ctx.cancel,
        progress: &|_, _| {},
        // Not used: only `path` is walked.
        roots_walk: &RootsWalkCache::default(),
    };
    let mut finding = None;
    if cfg.enabled.git {
        finding = git::evaluate(&hctx, path, ctx.config.scan.max_depth);
    }
    if finding.is_none() && cfg.enabled.web {
        finding = web::evaluate(&hctx, path);
    }
    let (finding, summary) = match finding {
        Some(finding) => (finding, summary),
        None => by_markers(&hctx, path, summary, &opts)?,
    };
    if ctx.cancel.is_cancelled() {
        return Err(FsError::Cancelled);
    }
    Ok(FolderEvaluation {
        finding: whole(finding, path, &hctx),
        summary,
    })
}

/// The verdict of H-UNK (§4.2.3, §4.5, §4.7) for a folder that is not in a
/// zone, and the summary for [`FolderEvaluation`]. The only error is
/// [`FsError::Cancelled`].
fn by_markers(
    hctx: &HeuristicContext<'_>,
    path: &Path,
    summary: FolderSummary,
    opts: &SummaryOptions,
) -> Result<(Finding, FolderSummary), FsError> {
    let env = hctx.env;
    let is_package = env
        .known_folder(KnownFolder::LocalAppData)
        .zip(path.parent())
        .is_some_and(|(local, parent)| eq_ci(parent, &local.join(PACKAGES)));
    let package = is_package
        .then(|| package_verdict(hctx, path, opts))
        .flatten();
    let mut rest_summary = None;
    let mut verdict = if let Some(verdict) = package {
        verdict
    } else {
        let now = OffsetDateTime::now_utc();
        let verdict = classify_by_markers_with(&summary, env, &hctx.cfg.thresholds, now);
        // Settings next to a cache (§4.5, T-07-16); nothing is claimed here.
        match rest_verdict(hctx, path, &verdict, hctx.claimed, opts, now)? {
            Some((of_rest, rest)) => {
                rest_summary = Some(rest);
                of_rest
            }
            None => verdict,
        }
    };
    if is_opaque_name(&file_name(path)) {
        verdict.confidence = (verdict.confidence - OPAQUE_PENALTY).max(0.0);
    }
    let judged = rest_summary.as_ref().unwrap_or(&summary);
    let mut finding = make_finding(path, &verdict, judged, HEURISTIC_ID, env);
    if verdict.confidence < hctx.cfg.unknown_threshold {
        finding.category = Category::Unknown;
        return Ok((finding, rest_summary.unwrap_or(summary)));
    }
    Ok((finding, summary))
}

/// `finding` for everything in `path`. The `git-bundle` alternative of a
/// repository is a finding of its own, which is not made here.
fn whole(mut finding: Finding, path: &Path, hctx: &HeuristicContext<'_>) -> Finding {
    finding.target = Target::FileSet {
        root: PathTemplate::from_path(path, hctx.env),
        resolved: path.to_path_buf(),
        include: Vec::new(),
        exclude: Vec::new(),
    };
    finding.id = FindingId::for_target(&finding.target);
    finding.tags.retain(|t| t != TAG_BUNDLE_AVAILABLE);
    finding.children.clear();
    finding
}
