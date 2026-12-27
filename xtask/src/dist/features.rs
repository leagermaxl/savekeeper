//! Which cargo features a release may have (FR-14-09).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::ensure;

/// Test hooks, recorded LLM answers, the developer tools of the web view. No crate of the
/// release may have a feature with such a name.
const FORBIDDEN: [&str; 3] = ["e2e", "replay", "devtools"];

/// Must be there. Without `tauri/custom-protocol` the program opens the address of the
/// development server instead of the embedded page.
const REQUIRED: [(&str, Option<&str>); 3] = [
    ("savekeeper-app", None),
    ("sk-cli", None),
    ("tauri", Some("custom-protocol")),
];

/// Features by crate name, those of all its versions together.
type Features = BTreeMap<String, BTreeSet<String>>;

/// Asks cargo which features `selection` has when it is built for `target`. Development and
/// build dependencies are left out: they are not in the programs, and cargo resolves their
/// features separately.
pub fn resolve(root: &Path, target: &str, selection: &[&str]) -> anyhow::Result<String> {
    let mut cargo = super::cargo(root);
    cargo
        .arg("tree")
        .args(selection)
        .args(["--target", target, "--edges", "normal"])
        .args(["--prefix", "none", "--format", "{p}|{f}"]);
    super::command_output(&mut cargo)
}

/// Checks the output of [`resolve`].
pub fn check(tree: &str) -> anyhow::Result<()> {
    let crates = parse(tree);
    let mut problems = Vec::new();
    for (name, feature) in REQUIRED {
        match (crates.get(name), feature) {
            (None, _) => problems.push(format!("{name} is not in the build")),
            (Some(features), Some(feature)) if !features.contains(feature) => {
                problems.push(format!("{name} has no feature `{feature}`"));
            }
            _ => {}
        }
    }
    for (name, features) in &crates {
        for feature in FORBIDDEN {
            if features.contains(feature) {
                problems.push(format!("{name} has the feature `{feature}`"));
            }
        }
    }
    ensure!(
        problems.is_empty(),
        "wrong features for a release (FR-14-09): {}",
        problems.join("; ")
    );
    Ok(())
}

/// Lines `name v1.2.3 (source)|feature,feature (*)`; `(*)` marks a repeated crate.
fn parse(tree: &str) -> Features {
    let mut crates = Features::new();
    for line in tree.lines() {
        let Some((package, features)) = line.rsplit_once('|') else {
            continue;
        };
        let name = package.split(' ').next().unwrap_or(package);
        let features = features.trim_end_matches(" (*)").split(',');
        crates.entry(name.to_owned()).or_default().extend(
            features
                .map(str::trim)
                .filter(|f| !f.is_empty())
                .map(str::to_owned),
        );
    }
    crates
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "\
savekeeper-app v0.1.0 (E:\\ws\\app\\src-tauri)|custom-protocol,default,embedded-manifest
sk-llm v0.1.0 (E:\\ws\\crates\\sk-llm)|
tauri v2.12.7|common-controls-v6,custom-protocol,default,wry
wry v0.57.4|os-webview

sk-cli v0.1.0 (E:\\ws\\crates\\sk-cli)|default,embedded-manifest
sk-llm v0.1.0 (E:\\ws\\crates\\sk-llm)| (*)
tauri v2.12.7|common-controls-v6,custom-protocol,default,wry (*)
";

    fn error(tree: &str) -> String {
        check(tree).unwrap_err().to_string()
    }

    #[test]
    fn release_features_pass() {
        check(GOOD).unwrap();
    }

    #[test]
    fn forbidden_features_are_found_in_any_crate() {
        let app = GOOD.replace("custom-protocol,default,emb", "custom-protocol,e2e,emb");
        assert!(error(&app).contains("savekeeper-app has the feature `e2e`"));
        let llm = GOOD.replace("sk-llm)|\n", "sk-llm)|mock,replay\n");
        assert!(error(&llm).contains("sk-llm has the feature `replay`"));
        let wry = GOOD.replace("os-webview", "devtools");
        assert!(error(&wry).contains("wry has the feature `devtools`"));
        let repeated = GOOD.replace("wry (*)", "devtools (*)");
        assert!(error(&repeated).contains("tauri has the feature `devtools`"));
    }

    #[test]
    fn a_build_that_opens_the_dev_server_fails() {
        let error = error(&GOOD.replace("v6,custom-protocol", "v6"));
        assert!(error.contains("tauri has no feature `custom-protocol`"));
    }

    #[test]
    fn output_without_the_programs_fails() {
        assert!(error("").contains("savekeeper-app is not in the build"));
        assert!(error("").contains("sk-cli is not in the build"));
    }

    /// The real workspace, without network. The crates of savekeeper-app must be in the cache of
    /// cargo: `cargo test --workspace` on Windows needs them anyway, but `cargo test -p xtask`
    /// alone on a new computer does not download them, and this test fails.
    #[cfg(windows)]
    #[test]
    fn cargo_reports_the_features_of_the_workspace() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let target = super::super::Target::X86_64.triple();
        let mut selection = super::super::SELECTION.to_vec();
        selection.push("--offline");
        check(&resolve(root, target, &selection).unwrap()).unwrap();

        selection.extend(["--features", "tauri/devtools"]);
        let error = error(&resolve(root, target, &selection).unwrap());
        assert!(
            error.contains("tauri has the feature `devtools`"),
            "{error}"
        );
    }
}
