//! What a scan is asked to do (SPEC-01 §4.4).

use std::path::PathBuf;

use sk_core::model::{CollectorToggles, LlmMode};

/// What to scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanOptions {
    /// Extra roots for heuristics (other drives ...).
    pub roots: Vec<PathBuf>,
    /// Collectors switched on or off.
    pub collectors: CollectorToggles,
    /// LLM mode.
    pub llm: LlmMode,
    /// Depth limit.
    pub max_depth: Option<u32>,
    /// Drives for heuristics (SPEC-07 §4.3.1); `None`: the default ones.
    pub drives: Option<Vec<char>>,
}
