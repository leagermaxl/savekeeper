//! Manifest, VERSIONINFO and icon of the built `savekeeper-cli.exe` (SPEC-14 §4.2, §4.11).

#![cfg(windows)]

use std::path::Path;

#[test]
fn manifest_version_info_and_icon() {
    let exe = Path::new(env!("CARGO_BIN_EXE_savekeeper-cli"));
    sk_testkit::assert_exe_resources(exe, "SaveKeeper command line", false);
}
