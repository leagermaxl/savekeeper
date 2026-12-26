//! Restore from a backup (SPEC-13, post-MVP).
//!
//! A backup is untrusted input: [`open`] refuses one whose paths lead out of it, and
//! nothing here ever writes to it.

mod container;
mod error;
mod manifest;
mod open;
mod paths;

pub use error::RestoreError;
pub use open::{open, BackupSource, OpenedBackup};

#[cfg(test)]
mod tests;
