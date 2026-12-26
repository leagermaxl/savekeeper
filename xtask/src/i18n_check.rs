//! `cargo xtask i18n-check`: the texts of the UI and the i18n keys of the Rust code
//! (SPEC-12 §4.8, SPEC-11 §4.7 and §4.17).
//!
//! - ru and en have the same keys, arguments and all plural forms, `$t(…)` references resolve;
//! - every key in the Rust sources has a text in both languages;
//! - every message of a `ScanIssue` has a kind in `sk_engine::journal`;
//! - every kind has a title and a hint in both languages.
//!
//! Keys of `rules/*.yaml`, unused texts and the arguments the code passes are checked by the
//! `i18n_keys` tests of the crates.

mod bindings;
mod functions;
mod keys;
mod kinds;
mod lexer;
mod lists;
mod modules;
#[cfg(test)]
mod tests;
mod texts;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context};
use sk_engine::journal::KNOWN_KEYS;

use keys::Keys;
use lists::NOT_ISSUES;
use texts::Texts;

/// Has the table of the kinds: a key in it is not used yet.
const JOURNAL: &str = "crates/sk-engine/src/journal.rs";

/// Has only helpers for tests.
const TESTKIT: &str = "sk-testkit";

pub fn run() -> anyhow::Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let report = check(&root, KNOWN_KEYS, kinds::all())?;
    if report.problems.is_empty() {
        println!(
            "i18n-check: OK ({} keys in Rust, {} with a kind, {} kinds)",
            report.keys,
            KNOWN_KEYS.len(),
            kinds::all().len()
        );
        return Ok(());
    }
    for problem in &report.problems {
        eprintln!("i18n-check: {problem}");
    }
    bail!("i18n-check: {} problem(s)", report.problems.len())
}

#[derive(Debug)]
struct Report {
    /// Sorted, without repeats.
    problems: BTreeSet<String>,
    /// Number of different keys in the sources.
    keys: usize,
}

/// Checks the repository in `root`. `known` are the keys with a kind, `kinds` all kinds.
fn check(root: &Path, known: &[&str], kinds: &[&str]) -> anyhow::Result<Report> {
    let mut problems = Vec::new();
    let texts = Texts::load(&root.join("app/src/i18n"), &mut problems)?;
    texts.check(&mut problems);

    let journal = root.join(JOURNAL);
    let mut sources = Vec::new();
    for src in crates(root)? {
        let (found, unread) = modules::sources(root, &src)?;
        sources.extend(found);
        problems.extend(unread);
    }
    let all = sources.len();
    sources.retain(|source| source.path != journal);
    if sources.len() == all {
        problems.push(format!("{JOURNAL}: the table of kinds is not found"));
    }
    let keys = keys::find(root, &sources, &texts.files, &mut problems);

    check_keys(&keys, &texts, known, &mut problems);
    check_known(&keys, &texts, known, &mut problems);
    check_kinds(&texts, kinds, &mut problems);
    Ok(Report {
        problems: problems.into_iter().collect(),
        keys: keys.len(),
    })
}

/// `src` of every crate that is part of the application.
fn crates(root: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let dir = root.join("crates");
    let mut out = vec![root.join("app/src-tauri/src")];
    let entries =
        std::fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))?;
    for entry in entries {
        let entry = entry?;
        let src = entry.path().join("src");
        if entry.file_name() != TESTKIT && src.is_dir() {
            out.push(src);
        }
    }
    Ok(out)
}

fn check_keys(keys: &Keys, texts: &Texts, known: &[&str], problems: &mut Vec<String>) {
    for (key, used) in keys {
        let place = &used.place;
        for lang in texts.missing(key) {
            problems.push(format!(
                "{place}: `{key}` has no {lang} text; if this is not a key, add it to NOT_KEYS in \
                 xtask/src/i18n_check/lists.rs"
            ));
        }
        if known.contains(&key.as_str()) {
            continue;
        }
        if used.issue {
            problems.push(format!(
                "{place}: `{key}` is a message without a kind; add it to `sk_engine::journal` \
                 (SPEC-11 §4.17)"
            ));
        } else if !is_not_issue(key) {
            problems.push(format!(
                "{place}: `{key}` has no kind; add it to `sk_engine::journal` (SPEC-11 §4.17), or, \
                 if it is never the message of a `ScanIssue`, to NOT_ISSUES in \
                 xtask/src/i18n_check/lists.rs"
            ));
        }
    }
}

fn is_not_issue(key: &str) -> bool {
    NOT_ISSUES.iter().any(|listed| {
        if listed.ends_with('.') {
            key.starts_with(listed)
        } else {
            key == *listed
        }
    })
}

/// A key with a kind that is not in the sources: it is gone, or the search does not see it.
fn check_known(keys: &Keys, texts: &Texts, known: &[&str], problems: &mut Vec<String>) {
    for key in known.iter().filter(|key| !keys.contains_key(**key)) {
        problems.push(format!(
            "`{key}` has a kind in `sk_engine::journal`, but is not found in the Rust sources"
        ));
        for lang in texts.missing(key) {
            problems.push(format!("`{key}` has a kind, but no {lang} text"));
        }
    }
}

fn check_kinds(texts: &Texts, kinds: &[&str], problems: &mut Vec<String>) {
    if kinds.is_empty() {
        problems.push("the kinds of `sk_engine::journal` are not found".to_owned());
    }
    for kind in kinds.iter().filter(|kind| **kind != kinds::WITHOUT_TEXTS) {
        for part in ["title", "hint"] {
            let key = format!("screen.journal.kind.{kind}.{part}");
            for lang in texts.missing(&key) {
                problems.push(format!("kind `{kind}`: `{key}` has no {lang} text"));
            }
        }
    }
}
