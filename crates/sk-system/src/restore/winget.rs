//! Programs of a backup through `winget import` (SPEC-13 FR-13-10, §4.5).
//!
//! Every package gets a run of its own: the exit code of a run with many packages does not tell
//! which of them failed, and one that winget does not know any more would stop the others. The
//! text of winget is translated, so it is used only for the progress.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use sk_core::env::Environment;
use sk_core::events::InstallStage;
use sk_core::CancellationToken;

use crate::cmd::{Cmd, CmdOutput, CmdRunner, OutputEncoding, SystemCmdRunner};
use crate::error::ExportError;
use crate::exporters::winget::{export_cmd, WingetExporter, OUTDATED};

/// Longest installation of one package: some download many GB.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);
/// As `system.winget_timeout_s` by default.
const LIST_TIMEOUT: Duration = Duration::from_secs(180);
/// Largest list of installed packages that is read.
const MAX_LIST: u64 = 16 << 20;

/// A source of winget that every computer has. Others are not used: their address in a backup
/// may be anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WingetSource {
    /// `winget`: the community repository.
    Winget,
    /// `msstore`: Microsoft Store.
    MsStore,
}

impl WingetSource {
    /// The source with this name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "winget" => Some(Self::Winget),
            "msstore" => Some(Self::MsStore),
            _ => None,
        }
    }

    /// `SourceDetails` as `winget export` writes them.
    fn details(self) -> Value {
        match self {
            Self::Winget => json!({
                "Argument": "https://cdn.winget.microsoft.com/cache",
                "Identifier": "Microsoft.Winget.Source_8wekyb3d8bbwe",
                "Name": "winget",
                "Type": "Microsoft.PreIndexed.Package"
            }),
            Self::MsStore => json!({
                "Argument": "https://storeedgefd.dsx.mp.microsoft.com/v9.0",
                "Identifier": "StoreEdgeFD",
                "Name": "msstore",
                "Type": "Microsoft.Rest"
            }),
        }
    }
}

/// A `PackageIdentifier` that follows the rules of its source.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageId {
    id: String,
    source: WingetSource,
}

impl PackageId {
    /// `None` if `id` cannot be a package of `source`. In `winget`: 2 to 8 parts of 1 to 32
    /// characters, separated by dots, at most 128 together. In `msstore`: 12 to 14 letters and
    /// digits.
    pub fn new(id: &str, source: WingetSource) -> Option<Self> {
        let is_forbidden = |c: char| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"')
                || matches!(c, '<' | '>' | '|')
        };
        let is_valid = match source {
            WingetSource::Winget => {
                let mut parts = id.split('.');
                id.chars().count() <= 128
                    && (2..=8).contains(&parts.clone().count())
                    && parts.all(|part| {
                        (1..=32).contains(&part.chars().count()) && !part.contains(is_forbidden)
                    })
            }
            WingetSource::MsStore => {
                (12..=14).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
            }
        };
        is_valid.then(|| Self {
            id: id.to_owned(),
            source,
        })
    }

    /// The identifier.
    pub fn as_str(&self) -> &str {
        &self.id
    }

    /// Where the package is.
    pub fn source(&self) -> WingetSource {
        self.source
    }

    /// The content of the file for [`Winget::install`]: this package alone, without a version,
    /// so winget installs the latest one.
    pub fn import_file(&self) -> Vec<u8> {
        let list = json!({
            "$schema": "https://aka.ms/winget-packages.schema.2.0.json",
            "CreationDate": "2026-01-01T00:00:00.000-00:00",
            "Sources": [{
                "Packages": [{ "PackageIdentifier": self.id }],
                "SourceDetails": self.source.details()
            }],
            "WinGetVersion": "1.4.0"
        });
        list.to_string().into_bytes()
    }
}

impl fmt::Display for PackageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.id)
    }
}

/// Why winget cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WingetError {
    /// It is not installed or does not start: "App Installer" of Microsoft Store has it.
    #[error("winget is not installed")]
    Missing,
    /// It is older than 1.4.
    #[error("winget is too old")]
    Outdated,
}

/// winget of this computer.
#[derive(Clone)]
pub struct Winget {
    runner: Arc<dyn CmdRunner>,
    program: String,
    version: String,
}

impl fmt::Debug for Winget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Winget")
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl Winget {
    /// Finds winget and starts `winget --version`: this blocks for up to 2 s.
    pub fn find(env: &Environment) -> Result<Self, WingetError> {
        if !cfg!(windows) {
            return Err(WingetError::Missing);
        }
        Self::from(&WingetExporter::new(), Arc::new(SystemCmdRunner), env)
    }

    fn from(
        exporter: &WingetExporter,
        runner: Arc<dyn CmdRunner>,
        env: &Environment,
    ) -> Result<Self, WingetError> {
        let (program, version) = exporter.find(env).map_err(|reason| match reason {
            OUTDATED => WingetError::Outdated,
            _ => WingetError::Missing,
        })?;
        Ok(Self {
            runner,
            program,
            version,
        })
    }

    /// Its version: `1.9.25200`.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// Identifiers of the installed packages, lowercase, by `winget export` into `list`, a file
    /// that does not exist yet. The caller removes it. A program that winget cannot match to a
    /// package of a source is not in the list.
    pub async fn installed(
        &self,
        list: &Path,
        cancel: &CancellationToken,
    ) -> Result<BTreeSet<String>, ExportError> {
        let cmd = export_cmd(&self.program, list).timeout(LIST_TIMEOUT);
        // The exit code says nothing: programs that no source has are normal (SPEC-06 §5).
        self.runner.run(cmd, cancel).await?;
        let file = std::fs::File::open(list)?;
        if file.metadata()?.len() > MAX_LIST {
            return Err(std::io::Error::from(std::io::ErrorKind::FileTooLarge).into());
        }
        let list: Value =
            serde_json::from_reader(std::io::BufReader::new(file)).map_err(std::io::Error::from)?;
        let sources = list.get("Sources").and_then(Value::as_array);
        let Some(sources) = sources else {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidData).into());
        };
        let packages = sources
            .iter()
            .filter_map(|source| source.get("Packages")?.as_array())
            .flatten();
        Ok(packages
            .filter_map(|package| package.get("PackageIdentifier")?.as_str())
            .map(str::to_lowercase)
            .collect())
    }

    /// Installs the package that `file` has ([`PackageId::import_file`]) and accepts its
    /// license agreement: only after the user has agreed to that. The exit code 0 means that it
    /// is installed now, or was before.
    ///
    /// `on_stage` gets the stages that the text of winget shows; a language it does not know
    /// has fewer of them. After [`ExportError::Timeout`] and [`ExportError::Cancelled`] winget
    /// and what it has started are ended, but an installer that runs as administrator may go on.
    /// When winget ends by itself, nothing else is.
    pub async fn install(
        &self,
        package: &PackageId,
        file: &Path,
        on_stage: &(dyn Fn(InstallStage) + Send + Sync),
        cancel: &CancellationToken,
    ) -> Result<CmdOutput, ExportError> {
        let args: [&OsStr; 6] = [
            "import".as_ref(),
            "--import-file".as_ref(),
            file.as_os_str(),
            "--accept-package-agreements".as_ref(),
            "--accept-source-agreements".as_ref(),
            "--disable-interactivity".as_ref(),
        ];
        let cmd = Cmd::new(&self.program)
            .args(args)
            .timeout(INSTALL_TIMEOUT)
            .encoding(OutputEncoding::Utf8)
            .keep_descendants();
        let on_line = |line: &str| {
            if let Some(stage) = stage(line, package.as_str()) {
                on_stage(stage);
            }
        };
        self.runner.run_lines(cmd, cancel, &on_line).await
    }
}

/// The stage that a line of winget announces. The first two do not depend on the language:
/// `Found Git [Git.Git] Version 2.4`, `Downloading https://…`.
fn stage(line: &str, id: &str) -> Option<InstallStage> {
    let line = line.trim().to_lowercase();
    if line.contains(&format!("[{}]", id.to_lowercase())) {
        return Some(InstallStage::Found);
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let is_address = |word: &&str| word.starts_with("https://") || word.starts_with("http://");
    // `License Url: https://…` belongs to the description.
    if (1..=3).contains(&words.len())
        && words.last().is_some_and(is_address)
        && !line.contains(": ")
    {
        return Some(InstallStage::Downloading);
    }
    let is_installing = ["starting package install", "запуск установки пакета"];
    is_installing
        .iter()
        .any(|text| line.starts_with(text))
        .then_some(InstallStage::Installing)
}

#[cfg(test)]
mod tests;
