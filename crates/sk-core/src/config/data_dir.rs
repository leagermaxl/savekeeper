//! Where the config and program data live (SPEC-01 §4.8.1, FR-01-05).

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use super::ConfigError;

const CONFIG_FILE: &str = "savekeeper.config.json";
const DATA_DIR: &str = "savekeeper-data";
const FALLBACK_DIR: &str = "SaveKeeper";

/// The config file and the `savekeeper-data` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    /// `savekeeper-data`.
    pub root: PathBuf,
    /// `savekeeper.config.json`.
    pub config_path: PathBuf,
    /// Next to the program (portable mode), not in `%LOCALAPPDATA%`.
    pub portable: bool,
}

impl DataDir {
    /// Next to the program if its folder is writable, else in
    /// `<local_app_data>\SaveKeeper`. The second one also for a program
    /// [inside a ZIP file](Self::is_inside_zip): its folder is writable, but Windows deletes
    /// it.
    pub fn locate(
        exe_dir: &Path,
        local_app_data: Option<&Path>,
        temp_dir: &Path,
    ) -> Result<DataDir, ConfigError> {
        if !Self::is_inside_zip(exe_dir, temp_dir) && is_writable(exe_dir) {
            return Ok(Self::at(exe_dir, true));
        }
        let base = local_app_data
            .ok_or(ConfigError::NoDataDir)?
            .join(FALLBACK_DIR);
        std::fs::create_dir_all(&base).map_err(|_| ConfigError::NoDataDir)?;
        if !is_writable(&base) {
            return Err(ConfigError::NoDataDir);
        }
        Ok(Self::at(&base, false))
    }

    /// Whether Explorer has put the program into `temp_dir` (`%TEMP%`) because it was started
    /// from inside a ZIP file (SPEC-14 §5).
    pub fn is_inside_zip(exe_dir: &Path, temp_dir: &Path) -> bool {
        // `%TEMP%` often has short names (`C:\Users\LONGNA~1\...`).
        let real = exe_dir
            .canonicalize()
            .ok()
            .zip(temp_dir.canonicalize().ok());
        let (exe_dir, temp_dir) = real.unwrap_or_else(|| (exe_dir.to_owned(), temp_dir.to_owned()));
        exe_dir.strip_prefix(temp_dir).is_ok_and(|inside| {
            inside
                .iter()
                .any(|name| is_zip_folder(&name.to_string_lossy()))
        })
    }

    /// Where `savekeeper-data` can be for a program in `exe_dir`: next to it and in
    /// `<local_app_data>\SaveKeeper`. Nothing is checked or created; the elevation
    /// helper accepts only these folders (SPEC-14 §4.5.3).
    #[cfg(windows)]
    pub(crate) fn candidates(exe_dir: &Path, local_app_data: Option<&Path>) -> Vec<PathBuf> {
        let fallback = local_app_data.map(|dir| dir.join(FALLBACK_DIR).join(DATA_DIR));
        std::iter::once(exe_dir.join(DATA_DIR))
            .chain(fallback)
            .collect()
    }

    fn at(base: &Path, portable: bool) -> Self {
        Self {
            root: base.join(DATA_DIR),
            config_path: base.join(CONFIG_FILE),
            portable,
        }
    }

    /// `logs/`.
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// `cache/`.
    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }

    /// `rules.d/`: user rules (SPEC-04).
    pub fn rules(&self) -> PathBuf {
        self.root.join("rules.d")
    }

    /// `scans/`: saved reports.
    pub fn scans(&self) -> PathBuf {
        self.root.join("scans")
    }

    /// Creates `savekeeper-data` and its subfolders.
    pub fn create_dirs(&self) -> std::io::Result<()> {
        for dir in [self.logs(), self.cache(), self.rules(), self.scans()] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

/// Whether Explorer gives such a name to the folder for a file opened from a ZIP:
/// `Temp1_<name>.zip`, in newer Windows 11 `<GUID>_<name>.zip.<suffix>`.
fn is_zip_folder(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let numbered = || {
        let (number, archive) = name.strip_prefix("temp")?.split_once('_')?;
        let is_number = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
        Some(is_number && archive.ends_with(".zip"))
    };
    let with_guid = || {
        let (guid, archive) = name.split_once('_')?;
        let (archive, suffix) = archive.rsplit_once('.')?;
        let is_guid = guid.len() == 36 && uuid::Uuid::try_parse(guid).is_ok();
        Some(is_guid && archive.ends_with(".zip") && !suffix.is_empty())
    };
    numbered().or_else(with_guid).unwrap_or(false)
}

/// Whether a probe file can be created and removed in `dir`.
fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".savekeeper-write-test-{}", std::process::id()));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            std::fs::remove_file(&probe).is_ok()
        }
        Err(_) => false,
    }
}
