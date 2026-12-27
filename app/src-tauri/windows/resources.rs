//! Application manifest, icon and version text of the Windows resources (SPEC-14 §4.2, §4.11), for the
//! build scripts of `savekeeper.exe` and `savekeeper-cli.exe`.

use std::env;
use std::error::Error;
use std::path::PathBuf;

#[path = "../../../crates/sk-core/build_git.rs"]
mod build_git;

/// Placeholder of the version in `savekeeper.exe.manifest`.
const VERSION: &str = "@VERSION@";

/// The only line of the manifest that a console program does not have.
const DPI: &str = "<dpiAwareness";

/// Root of the workspace: both crates are two folders below it.
fn root() -> Result<PathBuf, env::VarError> {
    let crate_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    Ok(crate_dir.join("..").join(".."))
}

/// The application manifest with the version of the workspace; `dpi_aware` for a program with
/// windows. The build script reruns when the file changes.
pub fn manifest(dpi_aware: bool) -> Result<String, Box<dyn Error>> {
    let path = root()?.join("app/src-tauri/windows/savekeeper.exe.manifest");
    println!("cargo:rerun-if-changed={}", path.display());
    let text = std::fs::read_to_string(&path)?;
    if !text.contains(VERSION) || !text.contains(DPI) {
        return Err(format!("{}: no {VERSION} or {DPI}", path.display()).into());
    }
    // Four numbers only: a pre-release has the number of its release.
    let version = format!(
        "{}.{}.{}.0",
        env::var("CARGO_PKG_VERSION_MAJOR")?,
        env::var("CARGO_PKG_VERSION_MINOR")?,
        env::var("CARGO_PKG_VERSION_PATCH")?
    );
    Ok(text
        .lines()
        .filter(|line| dpi_aware || !line.contains(DPI))
        .map(|line| line.replace(VERSION, &version) + "\n")
        .collect())
}

/// The icon of both programs. The build script reruns when it changes.
pub fn icon() -> Result<PathBuf, env::VarError> {
    let path = root()?.join("app/src-tauri/icons/icon.ico");
    println!("cargo:rerun-if-changed={}", path.display());
    Ok(path)
}

/// Text of `FileVersion` and `ProductVersion`, the same as `sk_core::version::with_date()`. The
/// build script reruns when the checked out commit changes.
pub fn version() -> Result<String, Box<dyn Error>> {
    let git = build_git::GitInfo::read(&root()?);
    for path in &git.watch {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    // As `sk_core::version::format_full`; a test compares them.
    let prefix = if git.hash == build_git::UNKNOWN {
        ""
    } else {
        "g"
    };
    let suffix = if git.dirty { ".dirty" } else { "" };
    let version = env::var("CARGO_PKG_VERSION")?;
    let today = time::OffsetDateTime::now_utc().date();
    Ok(format!("{version}+{prefix}{}{suffix} ({today})", git.hash))
}
