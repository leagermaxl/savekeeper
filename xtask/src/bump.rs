//! `cargo xtask bump <version>`: sets the version of the project (SPEC-14 §4.6).
//!
//! The version is in `[workspace.package]` of the root `Cargo.toml`; `Cargo.lock` (release
//! builds use `--locked`) and `app/package.json` follow it. Only the version strings are
//! replaced, the formatting stays.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use clap::Args;
use semver::Version;
use serde_json::Value;

/// Arguments of `cargo xtask bump`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct BumpArgs {
    /// New version without the `v` of the tag: `0.2.0`, `0.2.0-beta.1`.
    #[arg(value_parser = parse_version)]
    pub version: Version,
}

/// SemVer without build metadata: that part is the git hash (`sk_core::version::full`).
fn parse_version(text: &str) -> Result<Version, String> {
    let version = Version::parse(text).map_err(|e| e.to_string())?;
    if !version.build.is_empty() {
        return Err("build metadata (`+...`) is not allowed".to_owned());
    }
    Ok(version)
}

pub fn run(args: &BumpArgs) -> anyhow::Result<()> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = xtask.parent().unwrap_or(xtask);
    let old = bump(root, &args.version)?;
    println!("{old} -> {}", args.version);
    if !root.join("app").join("package.json").is_file() {
        println!("app/package.json does not exist, skipped");
    }
    Ok(())
}

/// Sets the version of the workspace in `root` and returns the old one. Nothing is written
/// unless every file can be updated.
fn bump(root: &Path, new: &Version) -> anyhow::Result<String> {
    let manifest_path = root.join("Cargo.toml");
    let manifest = read(&manifest_path)?;
    let span = workspace_version(&manifest)
        .with_context(|| format!("no [workspace.package] version in {}", show(&manifest_path)))?;
    let old = manifest[span.clone()].to_owned();
    let new = new.to_string();

    let mut writes: Vec<(PathBuf, String)> = Vec::new();
    let lock_path = root.join("Cargo.lock");
    let lock = read(&lock_path)?;
    writes.push((lock_path, bump_lock(&lock, &old, &new)));
    let package_path = root.join("app").join("package.json");
    if package_path.is_file() {
        let package = bump_package_json(&read(&package_path)?, &new)
            .with_context(|| show(&package_path).to_string())?;
        writes.push((package_path, package));
    }
    // Last: after a failed write the old version is still here, so the command can be repeated.
    writes.push((manifest_path, replace(&manifest, span, &new)));

    for (path, text) in writes {
        fs::write(&path, text).with_context(|| format!("cannot write {}", show(&path)))?;
    }
    Ok(old)
}

fn read(path: &Path) -> anyhow::Result<String> {
    fs::read_to_string(path).with_context(|| format!("cannot read {}", show(path)))
}

fn show(path: &Path) -> std::path::Display<'_> {
    path.display()
}

fn replace(text: &str, span: Range<usize>, new: &str) -> String {
    format!("{}{new}{}", &text[..span.start], &text[span.end..])
}

/// Where the value of `version = "..."` is in the `[workspace.package]` table.
fn workspace_version(manifest: &str) -> Option<Range<usize>> {
    let mut in_table = false;
    let mut start = 0;
    for line in manifest.split_inclusive('\n') {
        if line.trim_start().starts_with('[') {
            in_table = line.trim_start().starts_with("[workspace.package]");
        } else if in_table {
            if let Some(value) = toml_string(line, "version") {
                return Some(start + value.start..start + value.end);
            }
        }
        start += line.len();
    }
    None
}

/// Where the text between the quotes is in the line `key = "text"`.
fn toml_string(line: &str, key: &str) -> Option<Range<usize>> {
    let value = line
        .trim_start()
        .strip_prefix(key)?
        .trim_start()
        .strip_prefix('=')?
        .trim_start()
        .strip_prefix('"')?;
    let start = line.len() - value.len();
    Some(start..start + value.find('"')?)
}

/// Sets the version of the workspace crates: packages without `source` that have the `old` one.
fn bump_lock(lock: &str, old: &str, new: &str) -> String {
    const PACKAGE: &str = "[[package]]";
    let mut blocks = lock.split(PACKAGE);
    let mut out = blocks.next().unwrap_or_default().to_owned();
    for block in blocks {
        out.push_str(PACKAGE);
        let local = !block.lines().any(|line| line.starts_with("source = "));
        if local {
            let (from, to) = (
                format!("version = \"{old}\""),
                format!("version = \"{new}\""),
            );
            out.push_str(&block.replacen(&from, &to, 1));
        } else {
            out.push_str(block);
        }
    }
    out
}

/// Sets the top-level `version`. A nested `"version"` key is told apart by parsing the result.
fn bump_package_json(text: &str, new: &str) -> anyhow::Result<String> {
    const KEY: &str = "\"version\"";
    let mut expected: Value = serde_json::from_str(text)?;
    match expected.get_mut("version") {
        Some(version @ Value::String(_)) => *version = Value::from(new),
        _ => bail!("no top-level \"version\" string"),
    }
    for (at, _) in text.match_indices(KEY) {
        let rest = &text[at + KEY.len()..];
        let value = rest
            .trim_start()
            .strip_prefix(':')
            .and_then(|rest| rest.trim_start().strip_prefix('"'));
        let Some(value) = value else { continue };
        let start = text.len() - value.len();
        let Some(len) = value.find('"') else { continue };
        let candidate = replace(text, start..start + len, new);
        if serde_json::from_str::<Value>(&candidate).is_ok_and(|v| v == expected) {
            return Ok(candidate);
        }
    }
    bail!("cannot find the top-level \"version\" in the text")
}

#[cfg(test)]
#[path = "bump_tests.rs"]
mod tests;
