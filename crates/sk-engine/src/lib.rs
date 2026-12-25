//! Scan pipeline and backup job orchestration (SPEC-01 §4.4).

mod backup;
mod pipeline;
mod reports;
mod rules;

pub use backup::BackupJob;
pub use pipeline::{CloudConfirmation, ScanOptions, ScanPipeline};
pub use sk_core::error::EngineError;
pub use sk_llm::RequestPreview;
