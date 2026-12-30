//! What the user has chosen for a restore (SPEC-13 §4.7).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sk_backup::{is_valid_archive_path, BackupManifest, ManifestFinding, ManifestTarget};
use sk_core::env::{Environment, KnownFolder};
use sk_core::model::FindingId;
use sk_core::CancellationToken;
use sk_restore::{ConflictStrategy, PlanOptions};
use specta::Type;

use crate::error::CmdError;
use crate::folders;

/// Folder on the desktop for findings that have no place.
const DESKTOP_FOLDER: &str = "SaveKeeper";

/// Longest name of a folder there, in characters.
const MAX_NAME: usize = 80;

/// Options of `restore_plan`. Findings that the backup does not have mean nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RestoreOptionsDto {
    /// Findings the user does not want. What gets a place later is wanted.
    pub excluded: BTreeSet<FindingId>,
    /// What to do with files that exist and are different.
    pub strategy: RestoreStrategyDto,
    /// Another strategy for some findings.
    pub strategies: Vec<FindingStrategyDto>,
    /// Folders the user has picked instead of the former ones.
    pub folders: Vec<FindingFolderDto>,
    /// Findings that go to `SaveKeeper\<name>` on the desktop. A picked folder wins.
    pub to_desktop: Vec<DesktopFindingDto>,
}

/// «If the file already exists».
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RestoreStrategyDto {
    /// Leave it.
    #[default]
    Skip,
    /// Replace it, keep the old one.
    Overwrite,
    /// The same if the backup has a newer one, else leave it.
    NewerWins,
    /// Keep both.
    Rename,
}

/// The strategy of one finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FindingStrategyDto {
    /// The finding.
    pub id: FindingId,
    /// Its strategy.
    pub strategy: RestoreStrategyDto,
}

/// The folder of one finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FindingFolderDto {
    /// The finding.
    pub id: FindingId,
    /// An absolute path.
    pub folder: String,
}

/// A finding that goes to the desktop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DesktopFindingDto {
    /// The finding.
    pub id: FindingId,
    /// Its title as the user sees it. In the backup it may have keys of texts instead of words.
    pub name: String,
}

impl From<RestoreStrategyDto> for ConflictStrategy {
    fn from(strategy: RestoreStrategyDto) -> Self {
        match strategy {
            RestoreStrategyDto::Skip => Self::Skip,
            RestoreStrategyDto::Overwrite => Self::Overwrite,
            RestoreStrategyDto::NewerWins => Self::NewerWins,
            RestoreStrategyDto::Rename => Self::Rename,
        }
    }
}

impl From<ConflictStrategy> for RestoreStrategyDto {
    fn from(strategy: ConflictStrategy) -> Self {
        match strategy {
            ConflictStrategy::Skip => Self::Skip,
            ConflictStrategy::Overwrite => Self::Overwrite,
            ConflictStrategy::NewerWins => Self::NewerWins,
            ConflictStrategy::Rename => Self::Rename,
        }
    }
}

impl RestoreOptionsDto {
    /// The picked folders, or `folder_unreadable` for one that is not an absolute path. Where
    /// they lead is checked by the plan.
    pub(super) fn picked(&self) -> Result<BTreeMap<FindingId, PathBuf>, CmdError> {
        let folders = self.folders.iter();
        folders
            .map(|picked| Ok((picked.id.clone(), folders::absolute(&picked.folder)?)))
            .collect()
    }

    /// Options for all findings. `picked` are the folders of [`Self::picked`].
    pub(super) fn plan_options(
        &self,
        mut picked: BTreeMap<FindingId, PathBuf>,
        manifest: &BackupManifest,
        env: &Environment,
        cancel: CancellationToken,
    ) -> PlanOptions {
        if let Some(desktop) = env.known_folder(KnownFolder::Desktop) {
            let chosen = self.to_desktop.iter();
            let names: HashMap<_, _> = chosen.map(|it| (&it.id, it.name.as_str())).collect();
            for (id, folder) in desktop_folders(manifest, desktop, &names) {
                if names.contains_key(id) {
                    picked.entry(id.clone()).or_insert(folder);
                }
            }
        }
        let strategies = self.strategies.iter();
        PlanOptions {
            selection: None,
            default_strategy: self.strategy.into(),
            overrides: strategies
                .map(|it| (it.id.clone(), it.strategy.into()))
                .collect(),
            alt_roots: picked,
            // The restore itself compares every file with its hash (FR-13-03).
            verify_hashes: false,
            cancel,
        }
    }

    /// The findings to restore; `None` means all. What has its own button or its own checkbox
    /// does not depend on `excluded`.
    pub(super) fn selection(&self, manifest: &BackupManifest) -> Option<BTreeSet<FindingId>> {
        let findings = &manifest.findings;
        let is_excluded = |finding: &&ManifestFinding| {
            !matches!(finding.target, ManifestTarget::SystemExport { .. })
                && self.excluded.contains(&finding.id)
        };
        findings.iter().find(is_excluded)?;
        let wanted = findings.iter().filter(|finding| !is_excluded(finding));
        Some(wanted.map(|finding| finding.id.clone()).collect())
    }
}

/// A folder on the desktop for every finding, with its name of `names` or its title. All of them
/// are different, whatever is chosen: most findings keep theirs when others are added.
fn desktop_folders<'a>(
    manifest: &'a BackupManifest,
    desktop: &Path,
    names: &HashMap<&FindingId, &str>,
) -> Vec<(&'a FindingId, PathBuf)> {
    let root = desktop.join(DESKTOP_FOLDER);
    let mut taken = HashSet::new();
    // The last number of every title: a forged backup may have one title many times.
    let mut numbers = HashMap::<String, u32>::new();
    let mut folders = Vec::with_capacity(manifest.findings.len());
    for finding in &manifest.findings {
        let title = names.get(&finding.id).copied().unwrap_or(&finding.title);
        let title = folder_name(title, &finding.id);
        let mut name = title.clone();
        let number = numbers.entry(title.to_lowercase()).or_insert(1);
        while !taken.insert(name.to_lowercase()) {
            *number += 1;
            name = format!("{title} ({number})");
        }
        folders.push((&finding.id, root.join(name)));
    }
    folders
}

/// The title as a name of a folder. It comes from the backup, so it must not lead anywhere.
fn folder_name(title: &str, id: &FindingId) -> String {
    let title: String = title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .take(MAX_NAME)
        .collect();
    let title = title.trim_matches([' ', '.']);
    match is_valid_archive_path(title) {
        true => title.to_owned(),
        // Empty, or the name of a device. An identifier is a file name: `open` has checked it.
        false => format!("SaveKeeper {}", id.as_str()),
    }
}

#[cfg(test)]
#[path = "options_tests.rs"]
mod tests;
