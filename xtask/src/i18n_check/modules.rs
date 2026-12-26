//! The sources of a crate that are compiled outside its tests: files are found through `mod`
//! declarations, so test files are left out by their `#[cfg(test)]` and not by their names.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context;

use super::lexer::{group_end, lex, Tok, Token};

/// Tokens of a file without its attributes and test-only items.
#[derive(Debug)]
pub struct Source {
    pub path: PathBuf,
    /// `src` of the crate.
    pub krate: PathBuf,
    pub tokens: Vec<Token>,
}

/// A `mod name;` declaration.
#[derive(Debug, PartialEq, Eq)]
struct ModDecl {
    name: String,
    /// `#[path = "…"]`
    path: Option<String>,
    test: bool,
}

/// Sources of the crate in `src` of the repository `root`, and what keeps some of its files from being read.
pub fn sources(root: &Path, src: &Path) -> anyhow::Result<(Vec<Source>, Vec<String>)> {
    let mut files = Vec::new();
    rust_files(src, &mut files)?;
    let mut problems = Vec::new();
    let mut found = Vec::new();
    // File to whether only tests use it.
    let mut seen: BTreeMap<PathBuf, bool> = BTreeMap::new();
    let mut queue: Vec<(PathBuf, PathBuf, bool)> = ["lib.rs", "main.rs"]
        .iter()
        .map(|name| src.join(name))
        .filter(|root| root.is_file())
        .map(|root| (root, src.to_path_buf(), false))
        .collect();
    while let Some((file, children, test)) = queue.pop() {
        if seen
            .get(&file)
            .is_some_and(|only_tests| *only_tests <= test)
        {
            continue;
        }
        seen.insert(file.clone(), test);
        let text = std::fs::read_to_string(&file)
            .with_context(|| format!("cannot read {}", file.display()))?;
        let (tokens, mods) = split(&lex(&text));
        for decl in mods {
            let test = test || decl.test;
            match locate(&file, &children, &decl) {
                Some((path, children)) => queue.push((path, children, test)),
                None => problems.push(format!(
                    "{}: the file of `mod {}` is not found, so its keys are not \
                     checked; modules inside `mod name {{ … }}` are not supported",
                    shown(root, &file),
                    decl.name
                )),
            }
        }
        if !test {
            found.push(Source {
                path: file,
                krate: src.to_path_buf(),
                tokens,
            });
        }
    }
    for file in files.iter().filter(|file| !seen.contains_key(*file)) {
        problems.push(format!(
            "{}: no `mod` leads to this file, so its keys are not checked; crates in \
             src/bin are not supported",
            shown(root, file)
        ));
    }
    Ok((found, problems))
}

/// `path` for a message: from the root of the repository, with `/`.
pub fn shown(root: &Path, path: &Path) -> String {
    let path = path.strip_prefix(root).unwrap_or(path);
    path.to_string_lossy().replace('\\', "/")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    let entries =
        std::fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))?;
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            rust_files(&path, out)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

/// The file of a declaration in `file`, and the folder of the modules declared there.
fn locate(file: &Path, children: &Path, decl: &ModDecl) -> Option<(PathBuf, PathBuf)> {
    if let Some(path) = &decl.path {
        let dir = file.parent()?;
        let path = path.split('/').fold(dir.to_path_buf(), |mut path, part| {
            if part == ".." {
                path.pop();
            } else if part != "." {
                path.push(part);
            }
            path
        });
        let children = path.parent()?.to_path_buf();
        return path.is_file().then_some((path, children));
    }
    let own = children.join(&decl.name);
    [
        children.join(format!("{}.rs", decl.name)),
        own.join("mod.rs"),
    ]
    .into_iter()
    .find(|path| path.is_file())
    .map(|path| (path, own))
}

/// Separates `mod name;` declarations and drops attributes and test-only items.
fn split(tokens: &[Token]) -> (Vec<Token>, Vec<ModDecl>) {
    let mut kept = Vec::new();
    let mut mods = Vec::new();
    let mut i = 0;
    let (mut test, mut path) = (false, None);
    while let Some(token) = tokens.get(i) {
        if token.is(&Tok::Punct('#')) {
            let inner = tokens.get(i + 1).is_some_and(|t| t.is(&Tok::Punct('!')));
            let open = i + 1 + usize::from(inner);
            if tokens.get(open).is_some_and(|t| t.is(&Tok::Open('['))) {
                let end = group_end(tokens, open);
                let attribute = tokens.get(open + 1..end - 1).unwrap_or_default();
                if !inner {
                    test |= is_test_attribute(attribute);
                    path = path.or_else(|| path_attribute(attribute));
                }
                i = end;
                continue;
            }
        }
        if let Some((name, end)) = mod_declaration(tokens, i) {
            let path = path.take();
            mods.push(ModDecl { name, path, test });
            i = end;
        } else if test {
            i = item_end(tokens, i);
        } else {
            kept.push(token.clone());
            i += 1;
        }
        (test, path) = (false, None);
    }
    (kept, mods)
}

/// `[pub[(…)]] mod name;` at `i`: the name and the index after it.
fn mod_declaration(tokens: &[Token], mut i: usize) -> Option<(String, usize)> {
    if tokens.get(i)?.is_ident("pub") {
        i += 1;
        if tokens.get(i)?.is(&Tok::Open('(')) {
            i = group_end(tokens, i);
        }
    }
    let name = tokens.get(i + 1)?.ident()?;
    (tokens.get(i)?.is_ident("mod") && tokens.get(i + 2)?.is(&Tok::Punct(';')))
        .then(|| (name.to_owned(), i + 3))
}

/// End of the item, statement, field or match arm at `i`. When in doubt it is too early, never
/// too late: a test string is then reported instead of a real one being missed.
fn item_end(tokens: &[Token], mut i: usize) -> usize {
    while let Some(token) = tokens.get(i) {
        match token.tok {
            Tok::Open(bracket) => {
                i = group_end(tokens, i);
                if bracket == '{' {
                    return i;
                }
            }
            // The end of the list the item is the last one of.
            Tok::Close(_) => return i,
            Tok::Punct(';' | ',') => return i + 1,
            _ => i += 1,
        }
    }
    i
}

/// `#[test]`, `#[tokio::test]`, or a `cfg` that is never true outside tests.
fn is_test_attribute(attribute: &[Token]) -> bool {
    match attribute {
        [cfg, open, predicate @ .., _] if cfg.is_ident("cfg") && open.is(&Tok::Open('(')) => {
            needs_test(predicate)
        }
        [cfg, ..] if cfg.is_ident("cfg") => false,
        _ => attribute
            .iter()
            .take_while(|t| !matches!(t.tok, Tok::Open(_)))
            .last()
            .is_some_and(|t| t.is_ident("test")),
    }
}

/// Whether a `cfg` predicate is false without `test`.
fn needs_test(predicate: &[Token]) -> bool {
    match predicate {
        [test] => test.is_ident("test"),
        [all, open, list @ .., _] if all.is_ident("all") && open.is(&Tok::Open('(')) => {
            arguments(list).into_iter().any(needs_test)
        }
        [any, open, list @ .., _] if any.is_ident("any") && open.is(&Tok::Open('(')) => {
            arguments(list).into_iter().all(needs_test)
        }
        _ => false,
    }
}

/// The parts between the commas of a list, without a trailing empty one.
pub fn arguments(list: &[Token]) -> Vec<&[Token]> {
    let mut parts = Vec::new();
    let (mut start, mut i) = (0, 0);
    while let Some(token) = list.get(i) {
        match token.tok {
            Tok::Open(_) => {
                i = group_end(list, i);
                continue;
            }
            Tok::Punct(',') => {
                parts.push(&list[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < list.len() {
        parts.push(&list[start..]);
    }
    parts
}

fn path_attribute(attribute: &[Token]) -> Option<String> {
    match attribute {
        [path, equals, value] if path.is_ident("path") && equals.is(&Tok::Punct('=')) => {
            match &value.tok {
                Tok::Str(text) => Some(text.clone()),
                _ => None,
            }
        }
        _ => None,
    }
}
