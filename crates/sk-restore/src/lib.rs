//! Restore from a backup (SPEC-13, post-MVP).
//!
//! A backup is untrusted input: [`open`] refuses one whose paths lead out of it, and
//! nothing here ever writes to it. Only [`apply()`] changes this computer.

mod apply;
mod container;
mod error;
mod find;
mod manifest;
mod mapping;
mod open;
mod paths;
mod plan;
mod zip_end;

pub use apply::{
    apply, ApplySteps, FileCounts, JournalAction, JournalRecord, JournalStatus, NotRestored,
    RestoreContext, RestoreErrorCode, RestoreIssue, RestoreLog, RestoreReport, RestoreStatus,
    SkippedLink, StepResults, StepStatus,
};
pub use error::RestoreError;
pub use find::{find_backups, FoundBackup};
pub use open::{open, BackupSource, OpenedBackup};
pub use plan::{
    plan, ActionCount, BlockReason, Conflict, ConflictKind, ConflictStrategy, EntryProblem,
    FailedEntry, FileAction, PlanActionsSummary, PlanOptions, PlanStatus, PlanTotals, PlanWarning,
    PlannedDrivers, PlannedFinding, PlannedProgram, PlannedWifi, ProgramsPlan, RestorePlan,
    UnresolvedReason,
};

#[cfg(test)]
mod tests;
