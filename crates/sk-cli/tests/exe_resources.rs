//! Manifest and VERSIONINFO of the built `savekeeper-cli.exe` (SPEC-14 §4.2).

#![cfg(windows)]

use std::path::Path;

#[test]
fn manifest_and_version_info() {
    let exe = Path::new(env!("CARGO_BIN_EXE_savekeeper-cli"));
    sk_testkit::assert_exe_resources(exe, "SaveKeeper command line", false);
}
