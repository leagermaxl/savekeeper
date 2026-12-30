//! `cargo xtask dist`: the portable distribution (SPEC-14 §4.1, §4.7, §4.8).
//!
//! Separate steps, because a release signs the programs before they are packed:
//!
//! 1. `cargo xtask dist` checks the features, builds, puts both programs into
//!    `dist/SaveKeeper-<version>-windows-<arch>/` and checks the size;
//! 2. `cargo xtask licenses` lists the licenses;
//! 3. `cargo xtask dist --pack` packs them with the other files into the `.zip` next to that
//!    folder. A missing file, a too large program or programs that are not from a successful
//!    build of the current commit ([`marker`]) are an error.
//!
//! Nothing is deleted, only the files of an earlier run are replaced.

mod features;
mod marker;
mod pack;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, ensure, Context};
use clap::{Args, ValueEnum};
use serde::Deserialize;

use crate::licenses;
use marker::Sources;

/// The window and the command-line version.
const GUI_EXE: &str = "savekeeper.exe";
const CLI_EXE: &str = "savekeeper-cli.exe";

/// Limit for [`GUI_EXE`] (NFR-14-01).
const MAX_GUI_SIZE: u64 = 30 * 1024 * 1024;

/// What a release consists of; the feature check and the build must agree on it.
pub const SELECTION: [&str; 7] = [
    "-p",
    "savekeeper-app",
    "-p",
    "sk-cli",
    "--locked",
    "--features",
    "savekeeper-app/custom-protocol",
];

/// Cargo takes the flags from these variables instead of `.cargo/config.toml`, so the CRT
/// would not be static (SPEC-14 §4.1).
const FLAG_VARIABLES: [&str; 2] = ["RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"];

/// Arguments of `cargo xtask dist`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Args)]
pub struct DistArgs {
    /// Platform of the programs.
    #[arg(long, value_enum, default_value_t)]
    pub target: Target,
    /// Pack the programs that are already built into the release zip.
    #[arg(long)]
    pub pack: bool,
    /// Add the Ludusavi manifest of the repository for the first start without network.
    #[arg(long, requires = "pack")]
    pub bundle_manifest: bool,
    /// Make a zip for tests only, with `-incomplete` in the name: THIRD_PARTY_LICENSES.html may
    /// be missing, and the programs may be built from modified files or without git.
    #[arg(long, requires = "pack")]
    pub incomplete: bool,
}

/// Platforms of the release.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum Target {
    #[default]
    #[value(name = "x86_64-pc-windows-msvc")]
    X86_64,
    #[value(name = "aarch64-pc-windows-msvc")]
    Aarch64,
}

impl Target {
    pub fn triple(self) -> &'static str {
        match self {
            Target::X86_64 => "x86_64-pc-windows-msvc",
            Target::Aarch64 => "aarch64-pc-windows-msvc",
        }
    }

    /// `<arch>` in the name of the zip.
    fn arch(self) -> &'static str {
        match self {
            Target::X86_64 => "x86_64",
            Target::Aarch64 => "aarch64",
        }
    }
}

/// Name of the folder with the programs and, with `.zip`, of the archive (FR-14-01).
fn release_name(version: &str, target: Target) -> String {
    format!("SaveKeeper-{version}-windows-{}", target.arch())
}

pub fn run(args: &DistArgs) -> anyhow::Result<()> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = xtask.parent().unwrap_or(xtask);
    let workspace = Workspace::read(root)?;
    let name = release_name(workspace.version()?, args.target);
    let sources = Sources::read(root);
    if args.pack {
        let options = pack::Options {
            name: &name,
            sources: &sources,
            bundle_manifest: args.bundle_manifest,
            incomplete: args.incomplete,
        };
        let packed = pack::pack(root, &options)?;
        for (file, size) in &packed.files {
            println!("{size:>12}  {file}");
        }
        println!("dist: {}", packed.zip.display());
        return Ok(());
    }

    // First of all: if anything below fails, the programs of an earlier build must not be packed.
    let dist = root.join("dist");
    marker::start(&dist, &name)?;
    let overridden = FLAG_VARIABLES.map(|name| (name, env::var_os(name).is_some()));
    check_flag_variables(&overridden)?;
    features::check(&features::resolve(root, args.target.triple(), &SELECTION)?)?;
    println!("dist: features OK");

    build_frontend(root)?;
    let triple = args.target.triple();
    let build = ["build", "--release", "--target", triple];
    run_command(cargo(root).args(build).args(SELECTION))?;

    let built = workspace.target_directory.join(triple).join("release");
    let folder = dist.join(&name);
    let size = stage(&built, &folder)?;
    println!("dist: {GUI_EXE} {size} of {MAX_GUI_SIZE} bytes");
    println!("dist: {}", folder.display());
    check_size(size)?;
    marker::finish(&dist, &name, &sources, &Sources::read(root))?;
    println!(
        "dist: next `cargo xtask licenses`, which makes dist/{}, then \
         `cargo xtask dist --target {triple} --pack`",
        licenses::FILE
    );
    Ok(())
}

/// The subset of `cargo metadata --no-deps` that is used here.
#[derive(Debug, Deserialize)]
pub struct Workspace {
    pub workspace_root: PathBuf,
    target_directory: PathBuf,
    packages: Vec<Package>,
}

#[derive(Debug, Deserialize)]
struct Package {
    name: String,
    version: String,
}

impl Workspace {
    pub fn read(root: &Path) -> anyhow::Result<Workspace> {
        let args = ["metadata", "--no-deps", "--format-version", "1", "--locked"];
        let json = command_output(cargo(root).args(args))?;
        serde_json::from_str(&json).context("failed to parse `cargo metadata`")
    }

    fn version(&self) -> anyhow::Result<&str> {
        let app = self.packages.iter().find(|p| p.name == "savekeeper-app");
        Ok(&app.context("no savekeeper-app in the workspace")?.version)
    }
}

fn check_flag_variables(set: &[(&str, bool)]) -> anyhow::Result<()> {
    for (name, is_set) in set {
        ensure!(
            !is_set,
            "{name} is set: it replaces the flags of .cargo/config.toml, and the programs would \
             need the VC++ Redistributable (NFR-14-04). Unset it and run again"
        );
    }
    Ok(())
}

/// `pnpm build` in `app/`; `cargo build` embeds the result.
fn build_frontend(root: &Path) -> anyhow::Result<()> {
    // On Windows pnpm is usually `pnpm.cmd`, which only the shell finds by the bare name.
    let mut pnpm = if cfg!(windows) {
        let mut shell = Command::new("cmd");
        shell.args(["/C", "pnpm"]);
        shell
    } else {
        Command::new("pnpm")
    };
    run_command(pnpm.args(["-C", "app", "build"]).current_dir(root))
}

/// Copies both programs from `built` to `folder` and returns the size of the one with the
/// window. Too large a program is copied as well: it can be tried, `pack` refuses it.
fn stage(built: &Path, folder: &Path) -> anyhow::Result<u64> {
    fs::create_dir_all(folder).with_context(|| format!("cannot create {}", folder.display()))?;
    let copy = |exe: &str| {
        let (from, to) = (built.join(exe), folder.join(exe));
        fs::copy(&from, &to)
            .with_context(|| format!("cannot copy {} to {}", from.display(), to.display()))
    };
    copy(CLI_EXE)?;
    copy(GUI_EXE)
}

fn check_size(size: u64) -> anyhow::Result<()> {
    ensure!(
        size <= MAX_GUI_SIZE,
        "{GUI_EXE} is {size} bytes, the limit is {MAX_GUI_SIZE} (NFR-14-01); \
         `cargo bloat --release --crates -n 20` shows what takes the space"
    );
    Ok(())
}

pub fn cargo(root: &Path) -> Command {
    let mut cargo = Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()));
    cargo.current_dir(root);
    cargo
}

fn run_command(command: &mut Command) -> anyhow::Result<()> {
    println!("dist: {command:?}");
    let status = command
        .status()
        .with_context(|| format!("failed to run {command:?}"))?;
    if !status.success() {
        bail!("{command:?} failed ({status})");
    }
    Ok(())
}

pub fn command_output(command: &mut Command) -> anyhow::Result<String> {
    let output = command
        .output()
        .with_context(|| format!("failed to run {command:?}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("{command:?} failed ({}):\n{stderr}", output.status);
    }
    String::from_utf8(output.stdout).context("the output is not UTF-8")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_has_the_version_and_the_architecture() {
        assert_eq!(
            release_name("0.2.0-beta.1", Target::X86_64),
            "SaveKeeper-0.2.0-beta.1-windows-x86_64"
        );
        assert_eq!(
            release_name("1.0.0", Target::Aarch64),
            "SaveKeeper-1.0.0-windows-aarch64"
        );
    }

    #[test]
    fn target_names_are_the_triples() {
        for target in Target::value_variants() {
            let value = target.to_possible_value().unwrap();
            assert_eq!(value.get_name(), target.triple());
            assert!(target.triple().starts_with(target.arch()));
        }
    }

    #[test]
    fn a_flag_variable_stops_the_build() {
        check_flag_variables(&[("RUSTFLAGS", false)]).unwrap();
        let error = check_flag_variables(&[("A", false), ("RUSTFLAGS", true)]).unwrap_err();
        assert!(error.to_string().starts_with("RUSTFLAGS is set"));
    }

    #[test]
    fn the_size_limit_is_inclusive() {
        check_size(MAX_GUI_SIZE).unwrap();
        let error = check_size(MAX_GUI_SIZE + 1).unwrap_err().to_string();
        assert!(error.contains("31457281"), "{error}");
        assert!(error.contains("NFR-14-01"), "{error}");
    }

    #[test]
    fn staging_replaces_the_programs_and_keeps_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let (built, folder) = (dir.path().join("built"), dir.path().join("dist"));
        fs::create_dir_all(&built).unwrap();
        fs::create_dir_all(&folder).unwrap();
        fs::write(built.join(GUI_EXE), "new gui").unwrap();
        fs::write(built.join(CLI_EXE), "new cli").unwrap();
        fs::write(folder.join(GUI_EXE), "old").unwrap();
        fs::write(folder.join("notes.txt"), "mine").unwrap();

        assert_eq!(stage(&built, &folder).unwrap(), 7);
        let read = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(read(GUI_EXE), "new gui");
        assert_eq!(read(CLI_EXE), "new cli");
        assert_eq!(read("notes.txt"), "mine");
    }
}
