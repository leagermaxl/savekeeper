//! Scan pipeline and backup job orchestration (SPEC-01 §4.4).

mod backup;
mod pipeline;
mod reports;
mod rules;

pub use backup::BackupJob;
pub use pipeline::{ScanOptions, ScanPipeline};
pub use sk_core::error::EngineError;
