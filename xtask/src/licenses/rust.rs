//! The crates inside the programs, with the license texts that cargo-about finds.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, ensure, Context, Result};
use clap::ValueEnum;
use serde::Deserialize;

use super::files::{Files, Reviewed, REVIEWED};
use super::without_text::{self, Instead, Others, WITHOUT_TEXT};
use super::{clean, Component, Text, ALLOWED};
use crate::dist::{cargo, command_output, Target, Workspace, SELECTION};

/// Another version may read `about.toml` or write its JSON in another way.
const CARGO_ABOUT: &str = "cargo-about 0.9.3";

/// cargo-about reads one program at a time. The features are those of `SELECTION`.
const PROGRAMS: [(&str, &[&str]); 2] = [
    (
        "app/src-tauri/Cargo.toml",
        &["--features", "custom-protocol"],
    ),
    ("crates/sk-cli/Cargo.toml", &[]),
];

/// License files in subfolders that are not shown.
const NOT_SHOWN: [(&str, &str); 1] = [
    // zstd is under BSD-3-Clause or GPL-2.0, as the user chooses; this is GPL-2.0.
    ("zstd-sys", "zstd/COPYING"),
];

/// Name and version.
type Id = (String, String);

/// The subset of the JSON of cargo-about that is used here.
#[derive(Debug, Deserialize)]
struct About {
    licenses: Vec<License>,
    crates: Vec<Crate>,
}

/// One text and all crates with it.
#[derive(Debug, Deserialize)]
struct License {
    id: String,
    text: String,
    used_by: Vec<UsedBy>,
}

#[derive(Debug, Deserialize)]
struct UsedBy {
    #[serde(rename = "crate")]
    package: Package,
}

#[derive(Debug, Deserialize)]
struct Crate {
    package: Package,
    license: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Package {
    pub name: String,
    version: String,
    #[serde(default)]
    authors: Vec<String>,
    #[serde(default)]
    pub repository: Option<String>,
    manifest_path: PathBuf,
}

/// A crate as cargo-about sees it.
#[derive(Debug, Clone)]
pub struct Found {
    pub package: Package,
    pub license: String,
    /// Licenses and their texts.
    pub texts: BTreeSet<(String, String)>,
}

pub fn collect(root: &Path, problems: &mut Vec<String>) -> Result<Vec<Component>> {
    let workspace = Workspace::read(root)?.workspace_root;
    let mut inside = BTreeSet::new();
    for target in Target::value_variants() {
        inside.extend(crates_of(&tree(root, *target)?, &workspace)?);
    }
    let version = command_output(cargo(root).args(["about", "--version"])).with_context(|| {
        "cargo-about is needed: `cargo install cargo-about --locked --version 0.9.3`"
    })?;
    ensure!(
        version.trim() == CARGO_ABOUT,
        "{CARGO_ABOUT} is needed, this is {}",
        version.trim()
    );
    let mut abouts = Vec::new();
    for (manifest, features) in PROGRAMS {
        let json = command_output(&mut about(root, manifest, features)).context(
            "cargo-about failed. It runs without network, `cargo fetch --locked` downloads the \
             crates",
        )?;
        abouts.push(serde_json::from_str(&json).context("cannot parse the JSON of cargo-about")?);
    }
    components(root, &inside, abouts, &WITHOUT_TEXT, &REVIEWED, problems)
}

/// The crates that are linked into the programs: no build scripts, macros or tests.
fn tree(root: &Path, target: Target) -> Result<String> {
    let mut cargo = cargo(root);
    cargo
        .arg("tree")
        .args(SELECTION)
        .args(["--offline", "--target", target.triple()])
        .args(["--edges", "normal,no-proc-macro"])
        .args(["--prefix", "none", "--format", "{p}"]);
    command_output(&mut cargo)
}

fn about(root: &Path, manifest: &str, features: &[&str]) -> Command {
    let mut cargo = cargo(root);
    cargo
        .args(["about", "generate", "--frozen", "--fail"])
        .args(["--config", "about.toml", "--manifest-path", manifest])
        .args(features)
        .args(["--format", "json"]);
    cargo
}

/// Lines `name v1.2.3 (source)`. The source is missing for a crate of crates.io, and a folder in
/// `workspace` for a crate of our own, which is left out. `(*)` marks a repeated crate.
fn crates_of(tree: &str, workspace: &Path) -> Result<BTreeSet<Id>> {
    let mut crates = BTreeSet::new();
    for line in tree.lines().filter(|line| !line.is_empty()) {
        let mut parts = line.trim_end_matches(" (*)").splitn(3, ' ');
        let (Some(name), Some(version)) = (parts.next(), parts.next()) else {
            bail!("cannot read the line `{line}` of `cargo tree`");
        };
        let version = version
            .strip_prefix('v')
            .with_context(|| format!("no version in the line `{line}` of `cargo tree`"))?;
        let source = parts.next().unwrap_or_default();
        let source = source.trim_start_matches('(').trim_end_matches(')');
        if !Path::new(source).starts_with(workspace) {
            crates.insert((name.to_owned(), version.to_owned()));
        }
    }
    ensure!(!crates.is_empty(), "`cargo tree` shows no crates");
    Ok(crates)
}

fn components(
    root: &Path,
    inside: &BTreeSet<Id>,
    abouts: Vec<About>,
    list: &[(&str, Instead)],
    reviewed: &[Reviewed],
    problems: &mut Vec<String>,
) -> Result<Vec<Component>> {
    let found = merge(abouts);
    let others = Others {
        root,
        apache: apache(&found),
        crates: found.values().collect(),
    };
    let mut unused: BTreeSet<&str> = list.iter().map(|(name, _)| *name).collect();
    let mut used = BTreeSet::new();
    let mut components = Vec::new();
    for id in inside {
        let label = format!("crate {} {}", id.0, id.1);
        let Some(item) = found.get(id) else {
            problems.push(format!("{label} is not in the output of cargo-about"));
            continue;
        };
        let files = Files::read(item.package.manifest_path.parent().unwrap_or(Path::new("")))
            .with_context(|| format!("cannot read the files of {label}"))?;
        for path in files.unknown_native((&id.0, &id.1), reviewed, &mut used) {
            problems.push(format!(
                "{label} has the native code {path}. Find out where it comes from and whether \
                 its license is on the page, then add it to REVIEWED in \
                 xtask/src/licenses/files.rs"
            ));
        }
        let own = |text: &str| files.licenses.values().any(|file| file.contains(text));
        let mut texts = Vec::new();
        let mut notes = Vec::new();
        for (license, text) in &item.texts {
            if !ALLOWED.contains(&license.as_str()) {
                problems.push(format!("{label}: {license} is not on the allow-list"));
            }
            // cargo-about takes the standard text when it finds none, and does not say so.
            if own(text) {
                if license == "MPL-2.0" {
                    notes.push("Its source code is at the crates.io link.".to_owned());
                }
                texts.push(Text {
                    title: license.clone(),
                    body: text.clone(),
                });
                continue;
            }
            let entry = list.iter().find(|(name, _)| *name == id.0);
            let Some((name, instead)) = entry else {
                problems.push(format!(
                    "{label}: no text of {license} is found in the package. If a file has it, add \
                     the file to about.toml; if there is none, add the crate to WITHOUT_TEXT in \
                     xtask/src/licenses/without_text.rs"
                ));
                continue;
            };
            unused.remove(name);
            let has_files = !files.licenses.is_empty();
            match instead.replace(item, (license, text), has_files, &others) {
                Ok((text, why)) => {
                    texts.push(text);
                    notes.push(why);
                }
                Err(error) => problems.push(format!("{label}: {error:#}")),
            }
        }
        if item.texts.is_empty() {
            problems.push(format!("{label}: cargo-about found no license"));
        }
        texts.extend(notices(&id.0, &files.licenses, &item.texts));
        components.push(Component {
            name: id.0.clone(),
            version: id.1.clone(),
            license: item.license.clone(),
            url: format!("https://crates.io/crates/{}/{}", id.0, id.1),
            authors: item.package.authors.clone(),
            texts,
            notes,
        });
    }
    for name in unused {
        problems.push(format!(
            "crate {name} is in WITHOUT_TEXT of xtask/src/licenses/without_text.rs, but does not \
             need it"
        ));
    }
    for (number, item) in reviewed.iter().enumerate() {
        if !used.contains(&number) {
            let ((name, version), start) = (item.package, item.start);
            problems.push(format!(
                "{name} {version}, {start} ({}) is in REVIEWED of xtask/src/licenses/files.rs, \
                 but there is no such native code",
                item.why
            ));
        }
    }
    for name in without_text::unused_folders(root, list)? {
        problems.push(format!(
            "{}/{name} is not used: no such entry of kind Standard in WITHOUT_TEXT",
            without_text::FOLDER
        ));
    }
    Ok(components)
}

fn merge(abouts: Vec<About>) -> BTreeMap<Id, Found> {
    let mut found = BTreeMap::new();
    for about in abouts {
        for Crate { package, license } in about.crates {
            let id = (package.name.clone(), package.version.clone());
            found.entry(id).or_insert(Found {
                package,
                license,
                texts: BTreeSet::new(),
            });
        }
        for license in about.licenses {
            let text = clean(&license.text);
            for UsedBy { package } in license.used_by {
                if let Some(item) = found.get_mut(&(package.name, package.version)) {
                    item.texts.insert((license.id.clone(), text.clone()));
                }
            }
        }
    }
    found
}

/// The most common copy of Apache-2.0.
fn apache(found: &BTreeMap<Id, Found>) -> Option<&str> {
    let mut copies: BTreeMap<&str, usize> = BTreeMap::new();
    for (license, text) in found.values().flat_map(|item| &item.texts) {
        if license == "Apache-2.0" {
            *copies.entry(text).or_default() += 1;
        }
    }
    let (text, _) = copies.into_iter().max_by_key(|(_, count)| *count)?;
    Some(text)
}

/// Files for parts of the crate that come from elsewhere, and notices. Other files next to
/// `Cargo.toml` are licenses that are not used, such as `LICENSE-APACHE` of a crate under MIT.
fn notices(
    name: &str,
    files: &BTreeMap<String, String>,
    shown: &BTreeSet<(String, String)>,
) -> Vec<Text> {
    let is_notice = |path: &str| {
        let lower = path.to_ascii_lowercase();
        let words = ["notice", "copyright", "third"];
        !path.starts_with('.') && (path.contains('/') || words.iter().any(|w| lower.contains(w)))
    };
    let new = files.iter().filter(|(path, body)| {
        is_notice(path)
            && !NOT_SHOWN.contains(&(name, path.as_str()))
            && !shown.iter().any(|(_, text)| text == *body)
    });
    new.map(|(path, body)| Text {
        title: format!("{path} of {name}"),
        body: body.clone(),
    })
    .collect()
}

#[cfg(test)]
#[path = "rust_tests.rs"]
mod tests;
