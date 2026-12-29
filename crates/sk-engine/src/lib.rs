//! Orchestration of scans, backups and restores (SPEC-01 §4.4).

mod backup;
pub mod journal;
mod pipeline;
mod reports;
mod restore;
mod rules;
mod user_finding;

pub use backup::BackupJob;
pub use pipeline::{preview_items, CloudConfirmation, ScanOptions, ScanPipeline};
pub use reports::{
    list_scans, read_scan, read_selection, save_changed_scan, save_selection, ScanSummary,
};
pub use restore::{PreparedRestore, RestoreJob};
pub use sk_core::error::EngineError;
pub use sk_llm::RequestPreview;
pub use user_finding::UserFindingOutcome;
