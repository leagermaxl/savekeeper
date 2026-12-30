//! `cargo xtask licenses`: `dist/THIRD_PARTY_LICENSES.html`, the licenses of everything that is
//! inside `savekeeper.exe` and `savekeeper-cli.exe` (SPEC-14 FR-14-08, §4.7).
//!
//! - [`rust`]: the crates, found by `cargo tree`, with the texts that cargo-about finds;
//! - [`npm`]: the packages of the embedded page, read from `app/node_modules`;
//! - [`checked_in`]: what no package has, from `third_party/`: the texts of the WebView2 loader and
//!   the Ludusavi manifest;
//! - [`page`]: the HTML.
//!
//! Every component must have a license of [`ALLOWED`] and its text. Otherwise all problems are
//! printed, and the file stays empty, which `dist --pack` refuses. Nothing uses the network.

mod checked_in;
mod files;
mod npm;
mod page;
mod rust;
mod without_text;

use std::fs;
use std::path::Path;

use anyhow::{bail, ensure, Context};

use checked_in::CheckedIn;

/// Name of the page in `dist/` and in the zip.
pub const FILE: &str = "THIRD_PARTY_LICENSES.html";

/// The allow-list of `deny.toml` (SPEC-12 T-12-04), also in `about.toml`.
const ALLOWED: [&str; 8] = [
    "MIT",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "ISC",
    "Zlib",
    "Unicode-3.0",
    "MPL-2.0",
];

/// A crate or an npm package.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Component {
    name: String,
    version: String,
    /// The SPDX expression of the package.
    license: String,
    /// Page of this version in the registry, which has the source.
    url: String,
    authors: Vec<String>,
    texts: Vec<Text>,
    /// Shown next to the component.
    notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Text {
    /// Heading: the license or the name of the file.
    title: String,
    body: String,
}

/// The licenses that packages use now, and words that are in the text of each.
const WORDS: [(&str, &str); 6] = [
    ("MIT", "Permission is hereby granted, free of charge"),
    (
        "Apache-2.0",
        "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION",
    ),
    (
        "ISC",
        "Permission to use, copy, modify, and/or distribute this software",
    ),
    (
        "0BSD",
        "Permission to use, copy, modify, and/or distribute this software",
    ),
    (
        "BSD-2-Clause",
        "Redistribution and use in source and binary forms",
    ),
    (
        "BSD-3-Clause",
        "Redistribution and use in source and binary forms",
    ),
];

pub fn run() -> anyhow::Result<()> {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = xtask.parent().unwrap_or(xtask);
    let dist = root.join("dist");
    fs::create_dir_all(&dist).with_context(|| format!("cannot create {}", dist.display()))?;
    let file = dist.join(FILE);
    let write = |text: &str| {
        fs::write(&file, text).with_context(|| format!("cannot write {}", file.display()))
    };
    // First of all: if anything below fails, the page of an earlier run must not be packed.
    write("")?;

    let mut problems = Vec::new();
    let texts = CheckedIn::read(root, &mut problems);
    let html = build(root, &texts, problems)?;
    write(&html)?;
    println!("licenses: {} ({} bytes)", file.display(), html.len());
    Ok(())
}

/// The page. `problems` are those found before.
fn build(root: &Path, texts: &CheckedIn, mut problems: Vec<String>) -> anyhow::Result<String> {
    // If cargo-about is missing, the problems found before it are still worth to know.
    let crates = rust::collect(root, &mut problems).inspect_err(|_| print(&problems))?;
    let native = [texts.webview2(&crates, &mut problems)];
    let packages =
        npm::collect(&root.join("app"), &mut problems).inspect_err(|_| print(&problems))?;
    print(&problems);
    if !problems.is_empty() {
        bail!("licenses: {} problem(s), no page is made", problems.len());
    }
    let html = page::render(texts, &native, &crates, &packages)?;
    page::check(&html, texts)?;
    println!(
        "licenses: {} crates, {} npm packages",
        crates.len(),
        packages.len()
    );
    Ok(html)
}

fn print(problems: &[String]) {
    for problem in problems {
        eprintln!("licenses: {problem}");
    }
}

/// Whether the page in `path` is complete and made from the files that are in `root` now.
/// `dist --pack` calls it.
pub fn check(root: &Path, path: &Path) -> anyhow::Result<()> {
    let html =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let mut problems = Vec::new();
    let texts = CheckedIn::read(root, &mut problems);
    ensure!(problems.is_empty(), "{}", problems.join("; "));
    page::check(&html, &texts).with_context(|| {
        format!(
            "run `cargo xtask licenses`: {} is not usable",
            path.display()
        )
    })
}

/// A saved web page instead of the text itself.
fn is_html(text: &str) -> bool {
    let text = text.trim_start().to_ascii_lowercase();
    text.starts_with('<')
        || ["<!doctype", "<html", "<body"]
            .iter()
            .any(|tag| text.contains(tag))
}

/// Whether `text` has the words of the license `id`; `false` for a license not in [`WORDS`].
fn has_words(id: &str, text: &str) -> bool {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    WORDS
        .iter()
        .any(|(known, words)| *known == id && text.contains(words))
}

/// Whether `accept` holds for the SPDX expression: for one license of `A OR B`, for all of
/// `A AND B`. No dependency needs more than that here; other expressions are an error.
fn satisfies(expression: &str, accept: impl Fn(&str) -> bool) -> anyhow::Result<bool> {
    let list = expression.trim();
    let list = list
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .unwrap_or(list);
    let any = list.contains(" OR ");
    let ids: Vec<&str> = list
        .split(if any { " OR " } else { " AND " })
        .map(str::trim)
        .collect();
    let plain = |id: &&str| {
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.+".contains(&b))
    };
    ensure!(
        ids.iter().all(plain),
        "cannot read the license `{expression}`"
    );
    Ok(if any {
        ids.into_iter().any(accept)
    } else {
        ids.into_iter().all(accept)
    })
}

/// Line ends and the space around the text differ between copies of the same license.
fn clean(text: &str) -> String {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Writes stand-ins for all files that the page depends on to `root`, and returns the page.
    pub fn sample_page(root: &Path) -> String {
        let texts = checked_in::tests::sample(root);
        page::tests::sample(&texts)
    }

    /// The real dependencies with stand-ins for the texts in `third_party/`. By hand, because it
    /// needs cargo-about and `node_modules`: `cargo test -p xtask real_page -- --ignored`.
    #[test]
    #[ignore = "manual"]
    fn real_page_with_stand_ins() {
        let dir = tempfile::tempdir().unwrap();
        let texts = checked_in::tests::sample(dir.path());
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let html = build(root, &texts, Vec::new()).unwrap();
        let path = root.join("target/THIRD_PARTY_LICENSES-stand-ins.html");
        fs::write(&path, html).unwrap();
        println!("{}", path.display());
    }

    #[test]
    fn license_expressions() {
        let mit = |expression| satisfies(expression, |id| id == "MIT");
        for yes in [
            "MIT",
            "(MIT OR CC0-1.0)",
            "Apache-2.0 OR MIT",
            "MIT AND MIT",
        ] {
            assert!(mit(yes).unwrap(), "{yes}");
        }
        for no in ["GPL-3.0", "MIT AND GPL-3.0", "GPL-2.0 OR GPL-3.0"] {
            assert!(!mit(no).unwrap(), "{no}");
        }
        for unknown in [
            "",
            "SEE LICENSE IN x",
            "MIT AND (ISC OR MIT)",
            "MIT OR ISC AND Zlib",
        ] {
            mit(unknown).unwrap_err();
        }
    }

    #[test]
    fn copies_of_a_text_become_equal() {
        assert_eq!(clean("\u{feff}\r\n  A  \r\n\r\nB\r\n\r\n"), "  A\n\nB");
    }

    /// The first `<key> = [...]` with one string per line or in one line.
    fn list(file: &str, key: &str) -> Vec<String> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(file);
        let text = fs::read_to_string(path).unwrap();
        let (_, rest) = text.split_once(&format!("\n{key} = [")).unwrap();
        let (list, _) = rest.split_once(']').unwrap();
        let mut ids: Vec<String> = list
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
        ids.sort();
        ids
    }

    #[test]
    fn the_allow_lists_are_equal() {
        let mut allowed = ALLOWED.map(str::to_owned);
        allowed.sort();
        assert_eq!(list("deny.toml", "allow"), allowed);
        assert_eq!(list("about.toml", "accepted"), allowed);
    }
}
