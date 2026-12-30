//! Crates whose published package has no text of a license they offer.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{ensure, Context, Result};

use super::rust::Found;
use super::{clean, has_words, is_html, satisfies, Text};

/// Real texts from the repositories of the crates: `<crate>/LICENSE`.
pub const FOLDER: &str = "third_party/licenses";

/// What to show for a crate whose package has no text of a license it offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Instead {
    /// The text of Apache-2.0, which is the same for every work: it names no author.
    Apache,
    /// The file in [`FOLDER`]. As long as there is none, the standard text with its empty line
    /// for the author; the page says so.
    Standard,
    /// The text of this crate, which is in the same repository.
    SameRepository(&'static str),
}

/// Checked by hand (2026-12-29): the published package has no license file, only the license in
/// `Cargo.toml`. A crate that is not here and has no text is an error, and so is an entry that
/// is not needed any more.
pub const WITHOUT_TEXT: [(&str, Instead); 15] = [
    ("age", Instead::Apache),
    ("age-core", Instead::Apache),
    ("alloc-stdlib", Instead::SameRepository("alloc-no-stdlib")),
    ("cookie-factory", Instead::Standard),
    // Has only the text of CC0-1.0, which is not on the allow-list.
    ("dunce", Instead::Apache),
    ("fluent-langneg", Instead::Apache),
    ("include_dir", Instead::Standard),
    ("intl_pluralrules", Instead::Apache),
    ("io_tee", Instead::Apache),
    ("specta", Instead::Standard),
    ("specta-serde", Instead::Standard),
    ("specta-util", Instead::Standard),
    ("tauri-specta", Instead::Standard),
    ("webview2-com", Instead::Standard),
    ("webview2-com-sys", Instead::Standard),
];

/// The other crates, for [`Instead::replace`].
pub struct Others<'a> {
    /// The repository.
    pub root: &'a Path,
    pub apache: Option<&'a str>,
    pub crates: Vec<&'a Found>,
}

impl Instead {
    /// The text for `item` and the note about it. `standard` is the license that cargo-about
    /// chose and its standard text; `has_files` is whether the package has any license file.
    pub fn replace(
        self,
        item: &Found,
        standard: (&str, &str),
        has_files: bool,
        others: &Others<'_>,
    ) -> Result<(Text, String)> {
        let text = |title: &str, body: &str| Text {
            title: title.to_owned(),
            body: body.to_owned(),
        };
        ensure!(
            self == Instead::Apache || !has_files,
            "is in WITHOUT_TEXT of xtask/src/licenses/without_text.rs, but the package has a \
             license file now; add the file to about.toml"
        );
        let name = &item.package.name;
        Ok(match self {
            Instead::Apache => {
                ensure!(
                    satisfies(&item.license, |id| id == "Apache-2.0")?,
                    "`{}` does not offer Apache-2.0",
                    item.license
                );
                (
                    text(
                        "Apache-2.0",
                        others.apache.context("no copy of Apache-2.0")?,
                    ),
                    "Used under Apache-2.0. The package has no file with this text.".to_owned(),
                )
            }
            Instead::Standard => match checked_in(others.root, name, standard.0)? {
                Some(body) => (
                    text(standard.0, &body),
                    "The package has no license file; the text is from its repository.".to_owned(),
                ),
                None => (
                    text(&format!("{}, standard text", standard.0), standard.1),
                    "The package has no license file and no copyright line; this is the standard \
                     text of the license that it declares."
                        .to_owned(),
                ),
            },
            Instead::SameRepository(other) => {
                let source = others.crates.iter().find(|found| {
                    found.package.name == other
                        && item.package.repository.is_some()
                        && item.package.repository == found.package.repository
                });
                let copy = source
                    .and_then(|source| source.texts.iter().find(|(id, _)| id == standard.0))
                    .filter(|(_, body)| body != standard.1)
                    .with_context(|| format!("{other} of the same repository has no text"))?;
                (
                    text(&copy.0, &copy.1),
                    format!(
                        "The package has no license file; the text is that of {other}, which is \
                         in the same repository."
                    ),
                )
            }
        })
    }
}

/// The text in [`FOLDER`], `None` if there is no file.
fn checked_in(root: &Path, name: &str, license: &str) -> Result<Option<String>> {
    let path = root.join(FOLDER).join(name).join("LICENSE");
    if !path.exists() {
        return Ok(None);
    }
    let text =
        fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
    ensure!(
        has_words(license, &text) && !is_html(&text),
        "{FOLDER}/{name}/LICENSE is not a text of {license}"
    );
    Ok(Some(clean(&text)))
}

/// Folders in [`FOLDER`] that no entry of `list` uses.
pub fn unused_folders(root: &Path, list: &[(&str, Instead)]) -> Result<BTreeSet<String>> {
    let folder = root.join(FOLDER);
    let mut unused = BTreeSet::new();
    if folder.is_dir() {
        for entry in fs::read_dir(&folder)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if !list.contains(&(name.as_str(), Instead::Standard)) {
                unused.insert(name);
            }
        }
    }
    Ok(unused)
}
