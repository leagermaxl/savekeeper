//! «What the AI sees» of the settings screen (SPEC-08 §4.8 T-08-17, SPEC-11
//! §4.16): a few unknown folders of a finished scan exactly as the
//! `Classify` phase sends them.

use std::collections::HashMap;

use sk_core::config::Config;
use sk_core::env::Environment;
use sk_core::fs::FsScanner;
use sk_core::model::{LlmMode, ScanReport};
use sk_llm::{endpoint_is_local, first_items, item_for_prompt, LlmConfig, PREVIEW_SAMPLE_ITEMS};
use sk_scan::RealFs;

use super::classify::{peek, peek_allowed, targets, UnknownFolder};

/// Up to [`PREVIEW_SAMPLE_ITEMS`] unknown folders of `report` as a scan in
/// the mode `mode` would send them with the `llm` section of `config` (its
/// own `mode` is ignored): the elements of `items` of the request.
///
/// They are the first ones of a scan with an empty cache, chosen like there
/// (`max_items_per_scan`, order, the privacy check). The beginning of files
/// is read now, and only if the settings allow it for the destination of
/// `mode`: `allow_content_peek` for a server on this machine,
/// `allow_content_peek_cloud` for the cloud and for any other address.
///
/// Empty with [`LlmMode::Off`], without unknown folders (the UI shows
/// `sk_llm::example_items`) and when the environment of this machine, needed
/// to remove private names, cannot be read. No network and no API key.
/// Blocking: reads the environment and files.
pub fn preview_items(
    report: &ScanReport,
    config: &Config,
    mode: LlmMode,
) -> Vec<serde_json::Value> {
    let folders = unknown_folders(report, mode);
    if folders.is_empty() {
        return Vec::new();
    }
    match Environment::detect() {
        Ok(env) => preview(&folders, &config.llm, mode, &env, &RealFs::new(&env)),
        Err(error) => {
            tracing::warn!(%error, "no preview of unknown folders");
            Vec::new()
        }
    }
}

/// What the `Classify` phase of `mode` would classify in `report`.
fn unknown_folders(report: &ScanReport, mode: LlmMode) -> Vec<UnknownFolder> {
    if mode == LlmMode::Off {
        return Vec::new();
    }
    targets(&report.findings, &report.unknown_summaries)
}

fn preview(
    folders: &[UnknownFolder],
    cfg: &LlmConfig,
    mode: LlmMode,
    env: &Environment,
    scanner: &dyn FsScanner,
) -> Vec<serde_json::Value> {
    let max_items = usize::try_from(cfg.max_items_per_scan).unwrap_or(usize::MAX);
    let items = folders.iter().map(UnknownFolder::item).collect();
    let mut first = first_items(items, env, max_items, PREVIEW_SAMPLE_ITEMS);
    if peek_allowed(cfg, stays_here(cfg, mode)) {
        let by_id: HashMap<&str, &UnknownFolder> =
            folders.iter().map(|f| (f.id.as_str(), f)).collect();
        for item in &mut first {
            if let Some(unknown) = by_id.get(item.id.as_str()) {
                item.peek = peek(scanner, &unknown.folder, env);
            }
        }
    }
    first.iter().map(item_for_prompt).collect()
}

/// The data of `mode` does not leave this machine: `ClassifierInfo::is_local`
/// of its provider, without building it (that needs an API key). An invalid
/// address counts as another machine.
fn stays_here(cfg: &LlmConfig, mode: LlmMode) -> bool {
    mode == LlmMode::Local && endpoint_is_local(&cfg.local.endpoint).unwrap_or(false)
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
