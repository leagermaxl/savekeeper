//! `cargo xtask bindings`: TypeScript types, commands and events for the UI in
//! `app/src/bindings.ts` (SPEC-02 T-02-09, SPEC-11 T-11-02, SPEC-12 §4.9).
//!
//! The generator is a test of `savekeeper-app`, because only that crate knows the commands.
//! `xtask` runs it instead of depending on the crate: `cargo xtask` works without the system
//! libraries of Tauri, which on Linux are GTK and WebKit.

use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{ensure, Context};

/// In `app/src-tauri/src/bindings_tests.rs`: compares the file, or writes it with [`UPDATE`].
const GENERATOR: &str = "bindings::tests::committed_file_is_current";
const UPDATE: &str = "SK_UPDATE_BINDINGS";

pub fn run() -> anyhow::Result<()> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let mut command = Command::new(cargo);
    // `cargo run` describes xtask to this process. Build scripts that read these variables
    // (`ring`) would run again, and with them half of the build, here and in the next build.
    for (name, _) in std::env::vars_os() {
        let text = name.to_string_lossy();
        if text.starts_with("CARGO_PKG_") || text.starts_with("CARGO_MANIFEST_") {
            command.env_remove(&name);
        }
    }
    let output = command
        .args(["test", "--package", "savekeeper-app", "--bin", "savekeeper"])
        .args(["--", "--exact", GENERATOR])
        .env(UPDATE, "1")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")))
        .stderr(Stdio::inherit())
        .output()
        .context("failed to run `cargo test`")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    ensure!(output.status.success(), "the generator failed:\n{stdout}");
    // `cargo test` also succeeds when no test has this name.
    ensure!(
        stdout.contains("1 passed"),
        "no test `{GENERATOR}` in savekeeper-app:\n{stdout}"
    );
    println!("app/src/bindings.ts");
    Ok(())
}
