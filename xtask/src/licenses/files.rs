//! The files of a package that matter here: license texts and prebuilt native code.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use super::checked_in::WEBVIEW2_CRATE;

/// Prebuilt native code that somebody has looked at. Such a file can be linked into the programs
/// and come from somebody else than the crate, so any other is an error, and so is an entry that
/// is not needed any more.
#[derive(Debug)]
pub struct Reviewed {
    /// Name and version.
    pub package: (&'static str, &'static str),
    /// Start of the paths.
    pub start: &'static str,
    /// Why its license is on the page, or why none is needed.
    pub why: &'static str,
}

const fn reviewed(
    package: (&'static str, &'static str),
    start: &'static str,
    why: &'static str,
) -> Reviewed {
    Reviewed {
        package,
        start,
        why,
    }
}

const LOADER: &str = "the component `Microsoft WebView2 Loader`";
const IMPORT_LIBRARY: &str = "names of system functions, no code";

pub const REVIEWED: [Reviewed; 7] = [
    reviewed(
        ("ring", "0.17.14"),
        "pregenerated/",
        "assembled from the sources in the package",
    ),
    reviewed(WEBVIEW2_CRATE, "arm64/WebView2Loader", LOADER),
    reviewed(WEBVIEW2_CRATE, "x64/WebView2Loader", LOADER),
    reviewed(
        WEBVIEW2_CRATE,
        "x86/WebView2Loader",
        "for a platform without a release",
    ),
    reviewed(
        ("windows_aarch64_msvc", "0.52.6"),
        "lib/windows.",
        IMPORT_LIBRARY,
    ),
    reviewed(
        ("windows_aarch64_msvc", "0.53.1"),
        "lib/windows.",
        IMPORT_LIBRARY,
    ),
    reviewed(
        ("windows_x86_64_msvc", "0.53.1"),
        "lib/windows.",
        IMPORT_LIBRARY,
    ),
];

const NATIVE: [&str; 8] = ["lib", "a", "dll", "obj", "o", "exe", "so", "dylib"];

#[derive(Debug, Default)]
pub struct Files {
    /// Texts by paths with `/`. A file counts by its own name or by that of a folder:
    /// `.licenses/Somebody-MIT`.
    pub licenses: BTreeMap<String, String>,
    /// Paths of prebuilt native code.
    native: Vec<String>,
}

impl Files {
    pub fn read(root: &Path) -> Result<Files> {
        let mut files = Files::default();
        let mut folders = vec![(root.to_owned(), String::new(), false)];
        while let Some((folder, prefix, all)) = folders.pop() {
            for entry in fs::read_dir(&folder)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = format!("{prefix}{name}");
                let matches = (all && !is_source(&name)) || is_license_name(&name);
                if entry.file_type()?.is_dir() {
                    folders.push((entry.path(), format!("{path}/"), matches));
                } else if has_extension(&name, &NATIVE) {
                    files.native.push(path);
                } else if matches {
                    let text = fs::read_to_string(entry.path())
                        .with_context(|| format!("cannot read {}", entry.path().display()))?;
                    files.licenses.insert(path, super::clean(&text));
                }
            }
        }
        files.native.sort();
        Ok(files)
    }

    /// Native code of the crate that is not in `list`. The numbers of the entries that fit go to
    /// `used`.
    pub fn unknown_native(
        &self,
        (name, version): (&str, &str),
        list: &[Reviewed],
        used: &mut BTreeSet<usize>,
    ) -> Vec<&String> {
        let mut unknown = Vec::new();
        for path in &self.native {
            let entry = list
                .iter()
                .position(|item| item.package == (name, version) && path.starts_with(item.start));
            match entry {
                Some(number) => {
                    used.insert(number);
                }
                None => unknown.push(path),
            }
        }
        unknown
    }
}

/// `LICENSE`, `.licenses`, `license-mit`, `COPYING`, `NOTICE.txt`, but not `license.rs`.
pub fn is_license_name(name: &str) -> bool {
    const NAMES: [&str; 6] = [
        "licen",
        "unlicen",
        "copying",
        "copyright",
        "notice",
        "third-party",
    ];
    let lower = name.to_ascii_lowercase();
    let start = lower.trim_start_matches('.');
    NAMES.iter().any(|name| start.starts_with(name)) && !is_source(name)
}

/// Code and data, such as `Security/LicenseProtection/mod.rs` of the crate `windows`.
fn is_source(name: &str) -> bool {
    has_extension(name, &["rs", "c", "h", "js", "ts", "json", "toml", "spdx"])
}

fn has_extension(name: &str, list: &[&str]) -> bool {
    let extension = Path::new(name).extension().unwrap_or_default();
    list.iter().any(|item| extension.eq_ignore_ascii_case(item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_license_files() {
        for yes in [
            "LICENSE",
            "license-mit",
            "LICENCE.txt",
            ".licenses",
            "UNLICENSE",
            "COPYING",
            "NOTICE.md",
            "LICENSE_MIT",
            "CopyrightNotice.txt",
            "LICENSE.BSD-3-Clause",
            "THIRD-PARTY.txt",
        ] {
            assert!(is_license_name(yes), "{yes}");
        }
        for no in [
            "license.rs",
            "LICENSE.spdx",
            "copy.txt",
            "README.md",
            "src",
            "noticed.toml",
        ] {
            assert!(!is_license_name(no), "{no}");
        }
    }

    #[test]
    fn native_code_must_be_reviewed() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [
            "x64/WebView2LoaderStatic.lib",
            "x64/other.LIB",
            "a.dll",
            "b.o",
            "c.exe",
            "d.rs",
        ];
        for path in paths {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, [0xff, 0]).unwrap();
        }
        let files = Files::read(dir.path()).unwrap();
        let mut used = BTreeSet::new();
        let unknown = files.unknown_native(WEBVIEW2_CRATE, &REVIEWED, &mut used);
        assert_eq!(unknown, ["a.dll", "b.o", "c.exe", "x64/other.LIB"]);
        assert_eq!(
            REVIEWED[used.pop_first().unwrap()].start,
            "x64/WebView2Loader"
        );
        // Another version has to be reviewed again.
        for package in [(WEBVIEW2_CRATE.0, "9.0.0"), ("other", WEBVIEW2_CRATE.1)] {
            let unknown = files.unknown_native(package, &REVIEWED, &mut used);
            assert_eq!(unknown.len(), 5);
        }
        assert!(used.is_empty());
    }
}
