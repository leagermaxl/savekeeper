//! Version metadata of the build (SPEC-14 §4.6): `SK_GIT_HASH`, `SK_DIRTY` and
//! `SK_BUILD_DATE` for `src/version.rs`.
//!
//! The script reruns when the checked out commit or the sources of this crate change, not on
//! every build: a rerun recompiles `sk-core` and everything above it. So in incremental
//! development builds the date and the dirty flag are those of the last rerun.

mod build_git;

use std::error::Error;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn Error>> {
    let crate_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let root = crate_dir.join("..").join("..");
    let git = build_git::GitInfo::read(&root);

    for path in ["build.rs", "build_git.rs", "src"] {
        println!("cargo:rerun-if-changed={path}");
    }
    for path in &git.watch {
        println!("cargo:rerun-if-changed={}", path.display());
    }
    println!("cargo:rustc-env=SK_GIT_HASH={}", git.hash);
    println!("cargo:rustc-env=SK_DIRTY={}", git.dirty);
    // `Date` prints as `YYYY-MM-DD`.
    let today = time::OffsetDateTime::now_utc().date();
    println!("cargo:rustc-env=SK_BUILD_DATE={today}");
    Ok(())
}
