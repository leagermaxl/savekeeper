//! License texts in `third_party/`, for code and data whose license is in no package.

use std::fs;
use std::path::Path;

use anyhow::{ensure, Context, Result};

use super::without_text::FOLDER;
use super::{clean, is_html, Component, Text};

pub const WEBVIEW2: &str = "Microsoft WebView2 Loader";

/// `webview2-com-sys` links `WebView2LoaderStatic.lib` of Microsoft into `savekeeper.exe`. The
/// version of the SDK is in the version resource of `WebView2Loader.dll` next to it. With another
/// version of the crate both have to be checked again.
pub const WEBVIEW2_CRATE: (&str, &str) = ("webview2-com-sys", "0.39.1");
const WEBVIEW2_SDK: &str = "1.0.3800.47";

/// A text that somebody saved into the repository.
struct Expected {
    file: &'static str,
    source: &'static str,
    /// From each group at least one must be in the text, in any case. They only keep out a wrong
    /// file, such as an error page.
    words: &'static [&'static [&'static str]],
}

/// `WebView2LoaderStatic.lib` of this package is byte for byte the one in webview2-com-sys 0.39.1.
const WEBVIEW2_TEXT: Expected = Expected {
    file: "third_party/webview2/LICENSE.txt",
    source: "LICENSE.txt of the NuGet package Microsoft.Web.WebView2 1.0.3800.47, \
             https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47",
    words: &[&["Microsoft Corporation"], &["Redistribution"], &["AS IS"]],
};

/// The snapshot of the manifest is embedded in both programs (SPEC-05 FR-05-11).
const LUDUSAVI_TEXT: Expected = Expected {
    file: "third_party/ludusavi/LICENSE",
    source: "the file LICENSE of https://github.com/mtkennerly/ludusavi-manifest",
    words: &[
        &["Permission is hereby granted, free of charge"],
        &["Kennerly", "mtkennerly"],
    ],
};

/// Shorter is no license text, but an error message.
const MIN_LENGTH: usize = 300;

/// Everything else that the page depends on, with the `Cargo.toml` of the workspace members. The
/// lock files do not show which dependencies are only for development, and no features.
const LISTS: [&str; 5] = [
    "Cargo.lock",
    WORKSPACE,
    "app/pnpm-lock.yaml",
    "app/package.json",
    "about.toml",
];
const WORKSPACE: &str = "Cargo.toml";

impl Expected {
    fn check(&self, text: &str) -> Result<()> {
        let (file, source) = (self.file, self.source);
        ensure!(
            !text.trim().is_empty(),
            "{file} is missing or empty. It is {source}"
        );
        ensure!(!is_html(text), "{file} is a web page. It must be {source}");
        ensure!(
            text.len() >= MIN_LENGTH,
            "{file} is too short for a license. It must be {source}"
        );
        let words: Vec<&str> = text.split_whitespace().collect();
        let text = words.join(" ").to_lowercase();
        for group in self.words {
            ensure!(
                group.iter().any(|word| text.contains(&word.to_lowercase())),
                "{file} does not contain `{}`. It must be {source}. If it is, correct the words \
                 in xtask/src/licenses/checked_in.rs",
                group.join("` or `")
            );
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct CheckedIn {
    pub webview2: String,
    /// MIT.
    pub ludusavi: String,
    /// Hash of the files that the page depends on.
    pub inputs: String,
}

impl CheckedIn {
    pub fn read(root: &Path, problems: &mut Vec<String>) -> CheckedIn {
        let mut hash = blake3::Hasher::new();
        let mut add = |name: &str| {
            let text = fs::read_to_string(root.join(name)).ok();
            // The same on every computer, whatever git does with the line ends.
            let text = text.map(|text| text.replace("\r\n", "\n"));
            // The lengths keep the files apart.
            let length = text.as_ref().map_or(0, String::len);
            hash.update(format!("{name}\n{length}\n").as_bytes());
            hash.update(text.as_deref().unwrap_or_default().as_bytes());
            text
        };
        let mut lists: Vec<String> = LISTS.map(str::to_owned).to_vec();
        match members(root) {
            Ok(members) => lists.extend(members),
            Err(error) => problems.push(format!("{error:#}")),
        }
        for name in lists {
            if add(&name).is_none() {
                problems.push(format!("cannot read {name}"));
            }
        }
        let mut text = |expected: Expected| {
            let text = clean(&add(expected.file).unwrap_or_default());
            if let Err(error) = expected.check(&text) {
                problems.push(error.to_string());
            }
            text
        };
        let webview2 = text(WEBVIEW2_TEXT);
        let ludusavi = text(LUDUSAVI_TEXT);
        for name in folders(&root.join(FOLDER)) {
            add(&format!("{FOLDER}/{name}/LICENSE"));
        }
        CheckedIn {
            webview2,
            ludusavi,
            inputs: hash.finalize().to_hex().to_string(),
        }
    }

    /// The loader, if `crates` has the version of its crate that was checked.
    pub fn webview2(&self, crates: &[Component], problems: &mut Vec<String>) -> Component {
        let (name, version) = WEBVIEW2_CRATE;
        if !crates
            .iter()
            .any(|c| c.name == name && c.version == version)
        {
            problems.push(format!(
                "{name} is not {version} any more: check which WebView2 SDK it contains, then \
                 update {} and xtask/src/licenses/checked_in.rs",
                WEBVIEW2_TEXT.file
            ));
        }
        Component {
            name: WEBVIEW2.to_owned(),
            version: WEBVIEW2_SDK.to_owned(),
            license: "Microsoft, see the text".to_owned(),
            url: format!("https://www.nuget.org/packages/Microsoft.Web.WebView2/{WEBVIEW2_SDK}"),
            authors: vec!["Microsoft Corporation".to_owned()],
            texts: vec![Text {
                title: "LICENSE.txt of the WebView2 SDK".to_owned(),
                body: self.webview2.clone(),
            }],
            notes: vec![format!("Part of savekeeper.exe through the crate {name}.")],
        }
    }
}

/// `Cargo.toml` of the members of the workspace in `root`, sorted: folders and `folder/*` in
/// `members`. Not from `cargo metadata`, because `dist --pack` needs no cargo for the rest.
fn members(root: &Path) -> Result<Vec<String>> {
    let text = fs::read_to_string(root.join(WORKSPACE))
        .with_context(|| format!("cannot read {WORKSPACE}"))?;
    let list = text
        .split_once("\nmembers = [")
        .and_then(|(_, rest)| rest.split_once(']'))
        .with_context(|| format!("no `members` in {WORKSPACE}"))?
        .0;
    let mut members = Vec::new();
    for member in list.split('"').skip(1).step_by(2) {
        let Some(parent) = member.strip_suffix("/*") else {
            ensure!(
                !member.contains('*'),
                "cannot read the member `{member}` of {WORKSPACE}"
            );
            members.push(format!("{member}/Cargo.toml"));
            continue;
        };
        for name in folders(&root.join(parent)) {
            let manifest = format!("{parent}/{name}/Cargo.toml");
            if root.join(&manifest).is_file() {
                members.push(manifest);
            }
        }
    }
    ensure!(!members.is_empty(), "no members in {WORKSPACE}");
    members.sort();
    Ok(members)
}

/// Names of the entries, sorted; none if there is no such folder.
fn folders(path: &Path) -> Vec<String> {
    let entries = fs::read_dir(path).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::dist::{cargo, command_output};

    fn write(root: &Path, name: &str, text: &str) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    const MEMBER: &str = "crates/a/Cargo.toml";

    fn problems(root: &Path) -> Vec<String> {
        let mut problems = Vec::new();
        CheckedIn::read(root, &mut problems);
        problems
    }

    fn lists(root: &Path) {
        for name in LISTS {
            write(root, name, name);
        }
        let workspace = "[workspace]\nmembers = [\"app/src-tauri\", \"crates/*\"]\n";
        write(root, WORKSPACE, workspace);
        write(root, "app/src-tauri/Cargo.toml", "app");
        write(
            root,
            MEMBER,
            "[dependencies]\nx = \"1\"\n[dev-dependencies]\ny = \"1\"\n",
        );
    }

    /// Stand-ins in a temporary folder, not the real texts.
    pub fn sample(root: &Path) -> CheckedIn {
        lists(root);
        let filler = "\nfiller of a test".repeat(20);
        let text =
            format!("STAND-IN <webview2>\r\nMicrosoft Corporation, redistribution, as is{filler}");
        write(root, WEBVIEW2_TEXT.file, &text);
        let text = format!(
            "STAND-IN <ludusavi> of mtkennerly\nPermission is hereby granted,\nfree of charge{filler}"
        );
        write(root, LUDUSAVI_TEXT.file, &text);
        let mut problems = Vec::new();
        let texts = CheckedIn::read(root, &mut problems);
        assert!(problems.is_empty(), "{problems:?}");
        texts
    }

    #[test]
    fn a_missing_text_names_the_file_and_its_source() {
        let dir = tempfile::tempdir().unwrap();
        lists(dir.path());
        let problems = problems(dir.path());
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].starts_with("third_party/webview2/LICENSE.txt is missing"));
        assert!(problems[0].contains("nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47"));
        assert!(problems[1].starts_with("third_party/ludusavi/LICENSE is missing"));
        assert!(problems[1].contains("github.com/mtkennerly/ludusavi-manifest"));
    }

    #[test]
    fn a_wrong_text_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        sample(root);
        for expected in [WEBVIEW2_TEXT, LUDUSAVI_TEXT] {
            let path = root.join(expected.file);
            let good = fs::read_to_string(&path).unwrap();
            let page = format!("\n<!DOCTYPE html>\n<html><body>{good}</body></html>");
            let other = "Some other text of a license. ".repeat(20);
            for (bad, why) in [
                (" \n", "is missing or empty"),
                ("404: Not Found", "is too short"),
                (&page, "is a web page"),
                (&other, "does not contain"),
                (
                    &good.replace("Microsoft", "").replace("mtkennerly", ""),
                    "does not contain",
                ),
            ] {
                fs::write(&path, bad).unwrap();
                let problems = problems(root);
                assert_eq!(problems.len(), 1, "{problems:?}");
                let start = format!("{} {why}", expected.file);
                assert!(problems[0].starts_with(&start), "{problems:?}");
            }
            fs::write(&path, good).unwrap();
        }
        assert!(problems(root).is_empty());
    }

    #[test]
    fn the_source_has_the_version_of_the_sdk() {
        assert_eq!(WEBVIEW2_TEXT.source.matches(WEBVIEW2_SDK).count(), 2);
    }

    #[test]
    fn every_input_changes_the_hash() {
        let dir = tempfile::tempdir().unwrap();
        let mut seen = vec![sample(dir.path()).inputs];
        let read = || CheckedIn::read(dir.path(), &mut Vec::new()).inputs;
        assert_eq!(read(), seen[0]);
        let more = [
            WEBVIEW2_TEXT.file,
            LUDUSAVI_TEXT.file,
            "third_party/licenses/a/LICENSE",
            "app/src-tauri/Cargo.toml",
            "crates/new/Cargo.toml",
        ];
        for name in more.into_iter().chain(LISTS) {
            let old = fs::read_to_string(dir.path().join(name)).unwrap_or_default();
            write(dir.path(), name, &format!("{old}\nchanged"));
            let hash = read();
            assert!(!seen.contains(&hash), "{name}");
            seen.push(hash);
        }
    }

    #[test]
    fn a_dependency_that_is_not_only_for_development_any_more_changes_the_hash() {
        let dir = tempfile::tempdir().unwrap();
        let before = sample(dir.path()).inputs;
        let read = || CheckedIn::read(dir.path(), &mut Vec::new()).inputs;
        let old = fs::read_to_string(dir.path().join(MEMBER)).unwrap();
        write(dir.path(), MEMBER, "[dependencies]\nx = \"1\"\ny = \"1\"\n");
        assert_ne!(read(), before);
        // Line ends do not count.
        write(dir.path(), MEMBER, &old.replace('\n', "\r\n"));
        assert_eq!(read(), before);
    }

    #[test]
    fn the_members_are_those_of_cargo() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let args = ["metadata", "--no-deps", "--format-version", "1", "--locked"];
        let json = command_output(cargo(root).args(args)).unwrap();
        let json: serde_json::Value = serde_json::from_str(&json).unwrap();
        let workspace = Path::new(json["workspace_root"].as_str().unwrap());
        let packages = json["packages"].as_array().unwrap().iter();
        let mut expected: Vec<String> = packages
            .map(|package| {
                let path = Path::new(package["manifest_path"].as_str().unwrap());
                let path = path.strip_prefix(workspace).unwrap();
                path.to_str().unwrap().replace('\\', "/")
            })
            .collect();
        expected.sort();
        assert_eq!(members(root).unwrap(), expected);
    }

    #[test]
    fn another_version_of_the_loader_is_a_problem() {
        let texts = CheckedIn::default();
        let mut component = texts.webview2(&[], &mut Vec::new());
        component.name = "webview2-com-sys".to_owned();
        for (version, count) in [("0.39.1", 0), ("0.40.0", 1)] {
            component.version = version.to_owned();
            let mut problems = Vec::new();
            texts.webview2(&[component.clone()], &mut problems);
            assert_eq!(problems.len(), count);
        }
    }
}
