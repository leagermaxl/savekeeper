//! Restore from a backup (SPEC-13, post-MVP).
//!
//! A backup is untrusted input: [`open`] refuses one whose paths lead out of it, and
//! nothing here ever writes to it.

mod container;
mod error;
mod find;
mod manifest;
// `plan()` (T-13-03) is its caller.
#[cfg_attr(not(test), expect(dead_code, unused_imports))]
mod mapping;
mod open;
mod paths;
mod plan;
mod zip_end;

pub use error::RestoreError;
pub use find::{find_backups, FoundBackup};
pub use open::{open, BackupSource, OpenedBackup};
pub use plan::{BlockReason, PlanStatus, PlanWarning, UnresolvedReason};

#[cfg(test)]
mod tests;
