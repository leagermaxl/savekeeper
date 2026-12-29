//! Restore from a backup (SPEC-13, post-MVP).
//!
//! A backup is untrusted input: [`open`] refuses one whose paths lead out of it, and
//! nothing here ever writes to it. Only [`apply()`], [`rollback_files`] and [`rollback_registry`]
//! change this computer.

mod apply;
mod container;
mod error;
mod find;
mod manifest;
mod mapping;
mod open;
mod paths;
mod plan;
mod reg_file;
mod zip_end;

pub use apply::{
    apply, old_files_folder, rollback_files, rollback_registry, ApplySteps, DriversResult,
    FileCounts, JournalAction, JournalRecord, JournalStatus, NotRestored, ProgramOutcome,
    ProgramResult, RegistryCounts, RegistryRollbackReport, RestoreContext, RestoreErrorCode,
    RestoreIssue, RestoreLog, RestoreReport, RestoreStatus, RollbackReport, RollbackStatus,
    RollbackSummary, SkippedLink, StepResults, StepStatus, WifiOutcome, WifiResult,
};
pub use error::RestoreError;
pub use find::{find_backups, FoundBackup};
pub use open::{open, BackupSource, OpenedBackup};
pub use plan::{
    plan, ActionCount, BlockReason, Conflict, ConflictKind, ConflictStrategy, DamagedList,
    EntryProblem, FailedEntry, FileAction, ManualProgram, PlanActionsSummary, PlanOptions,
    PlanStatus, PlanTotals, PlanWarning, PlannedDrivers, PlannedFinding, PlannedProgram,
    PlannedRegistry, PlannedWifi, ProgramsPlan, RestorePlan, UnresolvedReason, UnsavedExport,
    UnsavedReason,
};
/// Packages of [`ProgramsPlan`].
pub use sk_system::{PackageId, WingetSource};

#[cfg(test)]
mod tests;
