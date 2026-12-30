//! The npm packages inside the embedded page, from `app/node_modules`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use serde::Deserialize;

use super::files::is_license_name;
use super::{clean, has_words, satisfies, Component, Text, ALLOWED};

/// Licenses allowed for one package only. 0BSD has no conditions at all.
const EXCEPTIONS: [(&str, &str); 1] = [("tslib", "0BSD")];

/// Development packages that still put their own code into the page: the base styles of Tailwind
/// and the module loader of Vite. Of `LICENSE.md` of Vite only the part before the second value
/// is about Vite, the rest is about the libraries of the build tool itself.
const BUILD_TOOLS: [(&str, Option<&str>); 2] = [
    ("tailwindcss", None),
    ("vite", Some("# Licenses of bundled dependencies")),
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    name: String,
    version: String,
    #[serde(default)]
    license: Option<String>,
    #[serde(default)]
    author: Option<Author>,
    #[serde(default)]
    dependencies: BTreeMap<String, String>,
    #[serde(default)]
    optional_dependencies: BTreeMap<String, String>,
    #[serde(default)]
    peer_dependencies: BTreeMap<String, String>,
    #[serde(default)]
    peer_dependencies_meta: BTreeMap<String, PeerMeta>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Author {
    Text(String),
    Object { name: String },
}

#[derive(Debug, Default, Deserialize)]
struct PeerMeta {
    #[serde(default)]
    optional: bool,
}

/// The `dependencies` of `app/package.json` with their own `dependencies`, and [`BUILD_TOOLS`].
/// Optional peers are only types. The versions must be those of `pnpm-lock.yaml`.
pub fn collect(app: &Path, problems: &mut Vec<String>) -> Result<Vec<Component>> {
    let lock = app.join("pnpm-lock.yaml");
    let lock =
        fs::read_to_string(&lock).with_context(|| format!("cannot read {}", lock.display()))?;
    let mut seen = BTreeSet::new();
    let mut found = BTreeMap::new();
    let mut peers = BTreeSet::new();
    // Folders to read and the end of the license text, if only a part counts.
    let mut queue: Vec<(PathBuf, Option<&str>)> = Vec::new();
    for name in read(app)?.dependencies.keys() {
        queue.push((
            resolve(app, name).with_context(|| missing(name, "app"))?,
            None,
        ));
    }
    for (name, end) in BUILD_TOOLS {
        queue.push((
            resolve(app, name).with_context(|| missing(name, "app"))?,
            end,
        ));
    }
    while let Some((folder, end)) = queue.pop() {
        let manifest = read(&folder)?;
        let key = (manifest.name.clone(), manifest.version.clone());
        if !seen.insert(key.clone()) {
            continue;
        }
        let id = format!("{}@{}", manifest.name, manifest.version);
        if !in_lock(&lock, &id) {
            problems.push(format!(
                "npm {id} is not in pnpm-lock.yaml; run `pnpm -C app install --frozen-lockfile`"
            ));
        }
        // The dependencies of a build tool are not in the page.
        if !BUILD_TOOLS.iter().any(|(tool, _)| *tool == manifest.name) {
            for name in manifest.dependencies.keys() {
                match resolve(&folder, name) {
                    Some(folder) => queue.push((folder, None)),
                    // npm lists an optional dependency in both tables.
                    None if manifest.optional_dependencies.contains_key(name) => {}
                    None => problems.push(missing(name, &id)),
                }
            }
            for name in manifest.optional_dependencies.keys() {
                queue.extend(resolve(&folder, name).map(|folder| (folder, None)));
            }
            for name in manifest.peer_dependencies.keys() {
                let meta = manifest.peer_dependencies_meta.get(name);
                if !meta.is_some_and(|meta| meta.optional) {
                    peers.insert((name.clone(), id.clone()));
                }
            }
        }
        match component(&folder, manifest, end) {
            Ok(component) => {
                found.insert(key, component);
            }
            Err(error) => {
                problems.push(format!("npm {id}: {error:#}"));
            }
        }
    }
    for (peer, id) in peers {
        if !seen.iter().any(|(name, _)| *name == peer) {
            problems.push(format!(
                "npm {id} needs {peer}, which is not in `dependencies` of app/package.json"
            ));
        }
    }
    Ok(found.into_values().collect())
}

fn missing(name: &str, from: &str) -> String {
    format!("npm {name}, a dependency of {from}, is not in node_modules; run `pnpm -C app install`")
}

fn read(folder: &Path) -> Result<Manifest> {
    let path = folder.join("package.json");
    let text = fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_slice(&text).with_context(|| format!("cannot parse {}", path.display()))
}

/// The folder of the package `name` for a module in `from`, found as Node.js does it.
fn resolve(from: &Path, name: &str) -> Option<PathBuf> {
    from.ancestors().find_map(|folder| {
        let mut path = folder.join("node_modules");
        path.extend(name.split('/'));
        // pnpm links the packages: the dependencies are next to the real folder.
        let real = fs::canonicalize(path).ok()?;
        real.join("package.json").is_file().then_some(real)
    })
}

/// Keys of the lock file: `name@version:`, in quotes if the name has a scope.
fn in_lock(lock: &str, id: &str) -> bool {
    lock.lines().any(|line| {
        let key = line.trim_start().strip_suffix(':');
        key.is_some_and(|key| key.trim_matches('\'') == id)
    })
}

fn component(folder: &Path, manifest: Manifest, end: Option<&str>) -> Result<Component> {
    let license = manifest.license.context("no license in package.json")?;
    let allowed =
        |id: &str| ALLOWED.contains(&id) || EXCEPTIONS.contains(&(manifest.name.as_str(), id));
    ensure!(
        satisfies(&license, allowed)?,
        "the license `{license}` is not on the allow-list"
    );
    let mut texts = Vec::new();
    for (title, path) in license_files(folder)? {
        let body = fs::read_to_string(&path).with_context(|| format!("cannot read {title}"))?;
        let body = match end {
            Some(end) => body
                .split_once(end)
                .map(|(start, _)| start)
                .with_context(|| format!("{title} has no line `{end}`"))?,
            None => &body,
        };
        texts.push(Text {
            title,
            body: clean(body),
        });
    }
    let has_text = |id: &str| allowed(id) && texts.iter().any(|text| has_words(id, &text.body));
    ensure!(
        satisfies(&license, has_text)?,
        "no text of the license `{license}` in the package"
    );
    let author = manifest.author.map(|author| match author {
        Author::Text(name) | Author::Object { name } => name,
    });
    Ok(Component {
        url: format!(
            "https://www.npmjs.com/package/{}/v/{}",
            manifest.name, manifest.version
        ),
        name: manifest.name,
        version: manifest.version,
        license,
        authors: author.into_iter().collect(),
        texts,
        notes: Vec::new(),
    })
}

/// Files in the folder of the package with the name of a license, sorted.
fn license_files(folder: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_license_name(&name) && entry.path().is_file() {
            files.insert(name, entry.path());
        }
    }
    Ok(files)
}

#[cfg(test)]
#[path = "npm_tests.rs"]
mod tests;
