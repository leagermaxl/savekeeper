//! Version of the program (SPEC-14 §4.6): SemVer of the workspace, git commit, build date.

use std::path::PathBuf;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::config::DataDir;

/// SemVer of the workspace, e.g. `0.1.0`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Short git hash, e.g. `1a2b3c4d`; `unknown` in a build without git.
pub const GIT_HASH: &str = env!("SK_GIT_HASH");
/// UTC date of the build, `YYYY-MM-DD`.
pub const BUILD_DATE: &str = env!("SK_BUILD_DATE");

/// `SK_DIRTY`: the build had uncommitted changes.
const DIRTY: &str = env!("SK_DIRTY");

/// Whether the build had uncommitted changes.
pub fn is_dirty() -> bool {
    DIRTY == "true"
}

/// The version for reports and backup manifests (`app_version`): `0.1.0+g1a2b3c4d`, with
/// `.dirty` for uncommitted changes; `0.1.0+unknown` in a build without git.
pub fn full() -> &'static str {
    static FULL: LazyLock<String> = LazyLock::new(|| format_full(VERSION, GIT_HASH, is_dirty()));
    &FULL
}

/// [`full`] with the build date for people: `0.1.0+g1a2b3c4d (2026-12-25)`.
pub fn with_date() -> &'static str {
    static WITH_DATE: LazyLock<String> = LazyLock::new(|| format!("{} ({BUILD_DATE})", full()));
    &WITH_DATE
}

fn format_full(version: &str, hash: &str, dirty: bool) -> String {
    // `g` marks a git hash, as in `git describe`.
    let prefix = if hash == "unknown" { "" } else { "g" };
    let suffix = if dirty { ".dirty" } else { "" };
    format!("{version}+{prefix}{hash}{suffix}")
}

/// What the UI shows about the program: the result of `app_info` (SPEC-11 §4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AppInfo {
    /// [`full`].
    pub version: String,
    /// [`GIT_HASH`].
    pub git_hash: String,
    /// [`BUILD_DATE`].
    pub build_date: String,
    /// `savekeeper-data` ([`DataDir::root`]).
    #[serde(with = "crate::serde_util::lossy_path")]
    #[specta(type = String)]
    pub data_dir: PathBuf,
    /// The data is next to the program, not in `%LOCALAPPDATA%`.
    pub portable: bool,
}

impl AppInfo {
    /// This build with its data in `data`.
    pub fn new(data: &DataDir) -> Self {
        Self {
            version: full().to_owned(),
            git_hash: GIT_HASH.to_owned(),
            build_date: BUILD_DATE.to_owned(),
            data_dir: data.root.clone(),
            portable: data.portable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_version_format() {
        assert_eq!(format_full("0.1.0", "1a2b3c4d", false), "0.1.0+g1a2b3c4d");
        assert_eq!(
            format_full("0.2.0-beta.1", "1a2b3c4d", true),
            "0.2.0-beta.1+g1a2b3c4d.dirty"
        );
        assert_eq!(format_full("0.1.0", "unknown", false), "0.1.0+unknown");
    }

    #[test]
    fn build_metadata_is_set() {
        let known = GIT_HASH.len() >= 8 && GIT_HASH.chars().all(|c| c.is_ascii_hexdigit());
        assert!(known || GIT_HASH == "unknown", "{GIT_HASH}");
        assert!(["true", "false"].contains(&DIRTY), "{DIRTY}");
        let date: Vec<_> = BUILD_DATE.split('-').map(str::len).collect();
        assert_eq!(date, [4, 2, 2], "{BUILD_DATE}");

        assert!(full().starts_with(&format!("{VERSION}+")), "{}", full());
        assert!(full().contains(GIT_HASH), "{}", full());
        assert_eq!(with_date(), format!("{} ({BUILD_DATE})", full()));
    }

    #[test]
    fn app_info_json() {
        let data = DataDir {
            root: PathBuf::from("X:/tools/savekeeper-data"),
            config_path: PathBuf::from("X:/tools/savekeeper.config.json"),
            portable: true,
        };
        let info = AppInfo::new(&data);
        assert_eq!(
            serde_json::to_value(&info).unwrap(),
            serde_json::json!({
                "version": full(),
                "git_hash": GIT_HASH,
                "build_date": BUILD_DATE,
                "data_dir": "X:/tools/savekeeper-data",
                "portable": true,
            })
        );
    }
}
