//! `ScanPipeline::evaluate_single` (SPEC-01 §4.4, SPEC-09 T-09-11): one
//! folder chosen by the user goes through the phases of a scan alone.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_core::collector::{CollectContext, ScanScope};
use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::error::{CollectorError, EngineError};
use sk_core::events::ScanPhase;
use sk_core::fs::{FsError, FsScanner};
use sk_core::model::{CollectorToggles, Evidence, EvidenceSource, Finding, Target};
use sk_core::path::eq_ci;
use sk_core::CancellationToken;
use sk_heuristics::{evaluate_folder, FolderEvaluation};
use sk_scan::RealFs;
use sk_score::{coverage, merge_by_id, score, validate_config, Coverage};
use time::OffsetDateTime;
use tokio::sync::mpsc::unbounded_channel;

use super::awake::Awake;
use super::classify::CloudQuestion;
use super::{Accumulated, Outcome, Run, ScanPipeline};
use crate::rules::RULES_ID;

/// i18n key of the evidence of a folder added by the user (SPEC-11 §4.7).
const USER_ADDED_KEY: &str = "evidence.user_added";

impl ScanPipeline {
    /// Evaluates one folder the user added by hand (SPEC-11 §4.13): rules →
    /// heuristics → measure → LLM (mode `llm.mode` of the config) → score.
    ///
    /// The finding is a `FileSet` of everything in `path` with
    /// [`EvidenceSource::User`] and `default_selected = true`, whatever it
    /// is. Category, application and title come from a rule for this folder,
    /// or from a rule whose folder holds it (then the title is the folder
    /// name), else from the heuristics and the LLM. `scan.ignored_templates`
    /// does not apply. The user is never asked: a classifier that needs a
    /// cloud confirmation is not used.
    ///
    /// `env` is the environment of the finished scan. Nothing is saved or
    /// reported; problems other than those below go to the log.
    ///
    /// Errors: [`EngineError::Cancelled`]; [`EngineError::Collector`] with
    /// [`CollectorError::Io`] if the folder is missing, cannot be read or is
    /// not a folder (a link is not one: it is not followed).
    pub async fn evaluate_single(
        &self,
        path: PathBuf,
        env: &Environment,
        cancel: CancellationToken,
    ) -> Result<Finding, EngineError> {
        // `C:\Foo\` and `C:\Foo` are one folder.
        let path: PathBuf = path.components().collect();
        // Nobody listens to the events.
        let (events, _) = unbounded_channel();
        let run = Run {
            events: &events,
            cancel: &cancel,
            awake: Awake::off(),
        };
        let ctx = CollectContext {
            env: Arc::new(env.clone()),
            config: Arc::clone(&self.config),
            scanner: self.scanner_for(env),
            events: events.clone(),
            cancel: cancel.clone(),
            scope: ScanScope::default(),
        };

        // The folder first: without it there is nothing to run the rules for.
        let FolderEvaluation { finding, summary } = run
            .phase(ScanPhase::Heuristics, heuristics(&ctx, &path))
            .await??;
        let rules = run
            .phase(ScanPhase::Collect, self.rule_findings(&ctx))
            .await?;
        let mut acc = Accumulated {
            findings: vec![explained(finding, rules, &path)],
            unknown_summaries: vec![summary],
            ..Accumulated::default()
        };
        run.phase(
            ScanPhase::Measure,
            self.measure(&ctx, self.config.scan.max_depth, &mut acc, &run),
        )
        .await?;
        run.phase(
            ScanPhase::Classify,
            self.classify(
                &ctx,
                self.config.llm.mode,
                CloudQuestion::Never,
                &mut acc,
                &run,
            ),
        )
        .await?;
        if cancel.is_cancelled() {
            return Err(EngineError::Cancelled);
        }
        for issue in &acc.issues {
            tracing::warn!(key = %issue.message_key, args = ?issue.message_args, "added folder");
        }
        acc.findings
            .pop()
            .filter(|f| f.stats.is_some())
            .map(|f| self.finish_single(f, env))
            // Gone or locked since the heuristics read it.
            .ok_or_else(|| unreadable(FsError::NotFound))
    }

    /// The configuration of the pipeline.
    pub(crate) fn config(&self) -> &Config {
        &self.config
    }

    /// The scanner of [`Self::with_scanner`], else the real file system.
    pub(crate) fn scanner_for(&self, env: &Environment) -> Arc<dyn FsScanner> {
        match &self.scanner {
            Some(scanner) => Arc::clone(scanner),
            None => Arc::new(RealFs::new(env)),
        }
    }

    /// The findings of the `rules` collector; its problems go to the log.
    async fn rule_findings(&self, ctx: &CollectContext) -> Vec<Finding> {
        let toggles = CollectorToggles {
            rules: true,
            games: false,
            system: false,
            heuristics: false,
        };
        let mut outcomes = Vec::new();
        let mut rules = self.builtin_collectors(&toggles, None, &mut outcomes).await;
        let replaced = self.collectors.iter().filter(|c| c.id() == RULES_ID);
        rules.extend(replaced.cloned());
        Self::run_collectors(ctx, rules, &mut outcomes).await;
        let mut findings = Vec::new();
        for outcome in outcomes {
            match outcome {
                Outcome::Output(out) => findings.extend(out.findings),
                Outcome::Failed(issue) => {
                    tracing::warn!(key = %issue.message_key, args = ?issue.message_args, "rules");
                }
            }
        }
        findings
    }

    /// The user's evidence, the score and the selection. The globs an LLM
    /// suggested are dropped: everything in the folder is saved.
    fn finish_single(&self, mut finding: Finding, env: &Environment) -> Finding {
        if let Target::FileSet {
            include, exclude, ..
        } = &mut finding.target
        {
            include.clear();
            exclude.clear();
        }
        finding.evidence.push(Evidence {
            source: EvidenceSource::User,
            message_key: USER_ADDED_KEY.to_owned(),
            message_args: BTreeMap::new(),
            confidence: 1.0,
            importance: None,
        });
        // Sorts the evidence by authority and the tags, as in a report.
        let mut finding = merge_by_id(vec![finding.clone()]).pop().unwrap_or(finding);
        let (cfg, _) = validate_config(&self.config.scoring);
        finding.score = Some(score(&finding, env, OffsetDateTime::now_utc(), &cfg));
        finding.default_selected = true;
        finding
    }
}

/// [`evaluate_folder`] on a blocking thread.
async fn heuristics(ctx: &CollectContext, path: &Path) -> Result<FolderEvaluation, EngineError> {
    let (ctx, path) = (ctx.clone(), path.to_path_buf());
    let task = tokio::task::spawn_blocking(move || evaluate_folder(&path, &ctx));
    match task.await {
        Ok(result) => result.map_err(unreadable),
        Err(error) => Err(CollectorError::Other(error.to_string()).into()),
    }
}

fn unreadable(error: FsError) -> EngineError {
    let error = match error {
        FsError::Cancelled => return EngineError::Cancelled,
        FsError::Io(error) => error,
        FsError::NotFound => io::Error::new(io::ErrorKind::NotFound, error),
        FsError::AccessDenied => io::Error::new(io::ErrorKind::PermissionDenied, error),
        error => io::Error::other(error),
    };
    CollectorError::Io(error).into()
}

/// `finding` of the heuristics with the category, application, title and
/// evidence of the rules for `path`: those whose folder is `path`, else the
/// one with the closest folder that holds it. A rule explains the folder, so
/// the guess of the heuristics is dropped, as in a scan; its tags stay.
fn explained(finding: Finding, rules: Vec<Finding>, path: &Path) -> Finding {
    let root = |f: &Finding| match &f.target {
        Target::FileSet { resolved, .. } => Some(resolved.clone()),
        _ => None,
    };
    let (exact, others): (Vec<Finding>, Vec<Finding>) = rules
        .into_iter()
        .partition(|f| root(f).is_some_and(|r| eq_ci(&r, path)));
    let found = if exact.is_empty() {
        others
            .into_iter()
            .filter(|f| coverage(&f.target, path) != Coverage::None)
            .max_by_key(|f| root(f).map_or(0, |r| r.components().count()))
            .map(|f| Finding {
                title: finding.title.clone(),
                notes_key: None,
                ..f
            })
            .into_iter()
            .collect()
    } else {
        exact
    };
    // One id, so that `merge_by_id` picks the category (SPEC-09 §4.3).
    let same_id: Vec<Finding> = found
        .into_iter()
        .map(|f| Finding {
            id: finding.id.clone(),
            target: finding.target.clone(),
            ..f
        })
        .collect();
    let Some(mut rule) = merge_by_id(same_id).pop() else {
        return finding;
    };
    rule.sensitivity = rule.sensitivity.max(finding.sensitivity);
    rule.tags.extend(finding.tags);
    rule
}
