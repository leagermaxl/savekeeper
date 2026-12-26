//! Test infrastructure: fixtures and fakes; use only as a dev-dependency (SPEC-12).
//!
//! - [`FakeProfile`]: a user profile from `fixtures/profiles/<name>.yaml`
//!   materialized in a temporary folder, with a matching `Environment::fake`.
//! - [`materialize_profile`]: the same into a given folder (`cargo xtask fixtures`).
//! - [`is_manual_profile`]: a profile too large for tests (`huge`).
//! - [`expected_findings`]: `fixtures/expected/<name>.findings.yaml`, the golden findings.
//! - [`mem_fixture`]: a `fixtures/fs/<name>.yaml` tree in a `sk_scan::MemFs`, without disk.
//! - [`collect_ctx`], [`drain_events`]: a collector context and its events.
//! - [`in_time`]: a time limit that a busy computer does not break.
//! - [`tree_hash`]: content hashes of a folder tree.
//! - `assert_exe_resources` (Windows): manifest and VERSIONINFO of a program.
//! - `exe_manifest` (Windows): the manifest, extracted with `mt.exe`.
//! - `RegTestKey` (Windows): a registry key deleted on drop.
//!
//! Helpers panic on failure: they are meant for tests only.

mod cache;
mod context;
#[cfg(windows)]
mod exe_resources;
mod expected;
mod fixture;
mod fixture_fs;
mod fixture_repeat;
mod git;
mod in_time;
mod materialize;
mod mem;
mod profile;
#[cfg(windows)]
mod reg;
mod tree;

pub use context::{collect_ctx, drain_events};
#[cfg(windows)]
pub use exe_resources::{assert_exe_resources, exe_manifest};
pub use expected::{expected_findings, ExpectedFinding};
pub use in_time::in_time;
pub use materialize::{is_manual_profile, materialize_profile};
pub use mem::mem_fixture;
pub use profile::FakeProfile;
#[cfg(windows)]
pub use reg::{RegTestKey, REG_TEST_PARENT};
pub use tree::tree_hash;

#[cfg(test)]
mod tests;
