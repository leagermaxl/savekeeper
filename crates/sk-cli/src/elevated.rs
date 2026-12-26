//! The hidden mode `--elevated-helper <task.json> --pipe <name>` (SPEC-14 §4.5).
//!
//! `ShellRunasBroker` starts this program with it through UAC. It is not a command: it is
//! not in `--help`, prints nothing and does not take the single-instance lock.

use std::ffi::OsString;
use std::process::ExitCode;

use sk_core::win::elevation::HelperRequest;

/// Runs the helper if the first argument asks for it.
pub(crate) fn run(args: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    HelperRequest::parse(args).map(HelperRequest::run)
}
