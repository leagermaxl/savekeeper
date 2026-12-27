//! Where every finding and file of a backup goes on this computer (SPEC-13 §4.2).
//!
//! The manifest is untrusted input. Its templates only choose a place below a folder that
//! this computer has, names cannot climb out of it, and [`Guard`] checks every path that
//! comes out. Only reads: existing folders are looked up, nothing is created.

mod drives;
mod guard;
mod names;
mod steam;
mod warnings;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf, Prefix};

use sk_backup::{
    is_valid_archive_path, BackupManifest, EntryKind, ManifestEntry, ManifestFinding,
    ManifestTarget,
};
use sk_core::env::{Environment, InstalledGame, KnownFolder};
use sk_core::model::{FindingId, RegHive};
use sk_core::template::{PathTemplate, ResolveContext, Token};

use crate::plan::{BlockReason, PlanStatus, UnresolvedReason};
use guard::Disk;
use steam::AccountChange;

pub(crate) use guard::{Guard, LocalDisk, Spot};
pub(crate) use warnings::warnings;

/// Place of a finding on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MappedFinding {
    /// `Ready`, `Unresolved` or `Blocked`.
    pub status: PlanStatus,
    /// Folder that gets the files, for [`Mapper::entry`]. For a single file it is the folder
    /// of the file. `None` if there is no place or the finding has no files.
    pub target_root: Option<PathBuf>,
    /// A folder to offer to the user instead: the same volume under another letter, or the
    /// usual folder for one from OneDrive.
    pub suggested_root: Option<PathBuf>,
    /// The letter, if the place comes from `{DRIVE:X}`.
    drive: Option<char>,
    /// The files go to another Steam account.
    account: Option<AccountChange>,
}

impl MappedFinding {
    fn new(status: PlanStatus) -> Self {
        Self {
            status,
            target_root: None,
            suggested_root: None,
            drive: None,
            account: None,
        }
    }

    /// `root` if nothing forbids it.
    fn at(root: PathBuf, checked: Result<(), BlockReason>) -> Self {
        Self {
            target_root: Some(root),
            ..Self::new(match checked {
                Ok(()) => PlanStatus::Ready,
                Err(reason) => PlanStatus::Blocked { reason },
            })
        }
    }
}

/// A template taken apart: its root token, and the names below it.
struct Place {
    root: Token,
    names: Vec<String>,
}

impl Place {
    /// `None` for a template that has no root token, or a name that needs escaping: the
    /// scanner writes the former only for network folders, and names such as `Windows.` or
    /// `Windows::$INDEX_ALLOCATION` are other spellings of a folder.
    fn parse(template: &PathTemplate) -> Option<Self> {
        let root = template.tokens().next().filter(Token::is_root)?;
        let names: Vec<String> = template
            .as_str()
            .split('\\')
            .skip(1)
            .map(str::to_owned)
            .collect();
        let valid = names.iter().all(|name| is_valid_archive_path(name));
        valid.then_some(Self { root, names })
    }

    /// Folder of the finding: for a single file, the one it is in.
    fn of(target: &ManifestTarget) -> Option<Self> {
        match target {
            ManifestTarget::FileSet { root, .. } => Self::parse(root),
            ManifestTarget::File { path } => {
                let mut place = Self::parse(path)?;
                place.names.pop()?;
                Some(place)
            }
            ManifestTarget::Registry { .. } | ManifestTarget::SystemExport { .. } => None,
        }
    }

    fn template(&self) -> Option<PathTemplate> {
        let mut text = self.root.to_string();
        for name in &self.names {
            text.push('\\');
            text.push_str(name);
        }
        PathTemplate::parse(&text).ok()
    }
}

/// Maps findings and files of one backup.
pub(crate) struct Mapper<'a> {
    manifest: &'a BackupManifest,
    env: &'a Environment,
    alt_roots: &'a BTreeMap<FindingId, PathBuf>,
    guard: Guard<'a>,
    /// Steam accounts here, the default one first.
    steam_users: Vec<String>,
    account: Option<AccountChange>,
}

impl<'a> Mapper<'a> {
    /// `alt_roots`: folders the user has chosen; they win over the backup.
    pub fn new(
        manifest: &'a BackupManifest,
        env: &'a Environment,
        alt_roots: &'a BTreeMap<FindingId, PathBuf>,
        disk: &'a dyn Disk,
    ) -> Self {
        let saved: BTreeSet<String> = manifest
            .findings
            .iter()
            .filter_map(|finding| Place::of(&finding.target))
            .filter_map(|place| steam::account(&place).map(str::to_owned))
            .collect();
        let steam_users = steam::users(env, disk);
        Self {
            manifest,
            env,
            alt_roots,
            guard: Guard::new(env, disk),
            account: AccountChange::find(&saved, &steam_users),
            steam_users,
        }
    }

    /// Where the files of `finding` go.
    pub fn finding(&mut self, finding: &ManifestFinding) -> MappedFinding {
        match &finding.target {
            ManifestTarget::Registry {
                hive: RegHive::Hklm,
                ..
            } => {
                return MappedFinding::new(PlanStatus::Blocked {
                    reason: BlockReason::ForeignHive,
                })
            }
            ManifestTarget::Registry { .. } | ManifestTarget::SystemExport { .. } => {
                return MappedFinding::new(PlanStatus::Ready)
            }
            ManifestTarget::FileSet { .. } | ManifestTarget::File { .. } => {}
        }
        if let Some(chosen) = self.alt_roots.get(&finding.id) {
            return match chosen_folder(chosen) {
                Some(root) => {
                    let checked = self.guard.check(&root, true);
                    MappedFinding::at(root, checked)
                }
                None => MappedFinding::new(PlanStatus::Blocked {
                    reason: BlockReason::InvalidPath,
                }),
            };
        }
        match Place::of(&finding.target) {
            Some(place) => self.place(finding, place),
            None => MappedFinding::new(PlanStatus::Unresolved {
                reason: UnresolvedReason::UnknownPlace,
            }),
        }
    }

    /// Path of the file or folder of `entry` in the `target_root` of its finding.
    pub fn entry(&mut self, root: &Path, entry: &ManifestEntry) -> Result<PathBuf, BlockReason> {
        let target = target(root, entry);
        self.guard
            .check(&target, entry.kind == EntryKind::Dir)
            .map(|()| target)
    }

    /// Whether the file `path` may be written.
    pub fn check_file(&mut self, path: &Path) -> Result<(), BlockReason> {
        self.guard.check(path, false)
    }

    /// `path` with its folder as it really is, so that two ways to a file can be compared.
    pub fn real(&mut self, path: &Path) -> PathBuf {
        self.guard.real(path)
    }

    fn place(&mut self, finding: &ManifestFinding, mut place: Place) -> MappedFinding {
        let account = self.account.as_ref();
        let account = account.filter(|change| change.apply(&mut place)).cloned();
        let game = self.game(finding, &place);
        if game.is_some() {
            steam::leave_library(&mut place);
        }
        let ctx = ResolveContext {
            game_dir: game.map(|game| game.install_dir.clone()),
            steam_user_ids: self.steam_users.clone(),
            store_game_id: game.map(|game| game.store_game_id.clone()),
            game_dir_name: game.and_then(|game| {
                let name = game.install_dir.file_name()?;
                Some(name.to_string_lossy().into_owned())
            }),
        };
        let drive = match place.root {
            Token::Drive(letter) => Some(letter),
            _ => None,
        };
        let has_drive = drive.is_none_or(|letter| drives::usable(self.env, letter));
        let root = place
            .template()
            .filter(|_| has_drive && place.root != Token::AllDrives)
            .and_then(|template| template.resolve(self.env, &ctx).into_iter().next());
        let mapped = match root {
            Some(root) => {
                let checked = self.guard.check(&root, true);
                let is_protected = checked == Err(BlockReason::ProtectedLocation);
                match &finding.app {
                    // The folder is open once the program is there and is known as a launcher
                    // or a game.
                    Some(app) if is_protected && self.guard.misses_program(&root) => {
                        MappedFinding::new(PlanStatus::Unresolved {
                            reason: UnresolvedReason::ProgramMissing {
                                app: app.name.clone(),
                            },
                        })
                    }
                    _ => MappedFinding::at(root, checked),
                }
            }
            None => MappedFinding::new(PlanStatus::Unresolved {
                reason: missing(finding, &place),
            }),
        };
        MappedFinding {
            suggested_root: self.suggested(&place, mapped.target_root.is_none()),
            drive,
            account,
            ..mapped
        }
    }

    /// The installed game a place depends on: for `{GAME_DIR}`, and for a folder in a Steam
    /// library, because the scanner writes `{GAME_DIR}` as such a folder (SPEC-05 §4.7) and
    /// the game may be in another library here.
    fn game(&self, finding: &ManifestFinding, place: &Place) -> Option<&'a InstalledGame> {
        let ids = &finding.app.as_ref()?.source_ids;
        let in_library = steam::in_library(place);
        let by_token = place.root == Token::GameDir
            || place
                .names
                .iter()
                .any(|name| name.contains("{STORE_GAME_ID}") || name.contains("{GAME_DIR_NAME}"));
        self.env
            .launchers
            .iter()
            .filter(|launcher| by_token || (in_library && launcher.id == steam::STEAM))
            .find_map(|launcher| {
                let id = ids.get(&launcher.id)?;
                let mut games = launcher.games.iter();
                games.find(|game| game.store_game_id == *id)
            })
    }

    fn suggested(&self, place: &Place, unresolved: bool) -> Option<PathBuf> {
        match place.root {
            Token::Drive(letter) => {
                let now = drives::moved(self.manifest, self.env, letter)?;
                let place = Place {
                    root: Token::Drive(now),
                    names: place.names.clone(),
                };
                self.resolve(&place)
            }
            Token::OneDrive if unresolved => self.instead_of_onedrive(place),
            _ => None,
        }
    }

    /// The usual folder for one from OneDrive: `{ONEDRIVE}\Pictures\x` → `{PICTURES}\x`, if
    /// Pictures were there, anything else → `{DOCUMENTS}`.
    fn instead_of_onedrive(&self, place: &Place) -> Option<PathBuf> {
        let folders = &self.manifest.environment.known_folders;
        let moved = folders.iter().filter_map(|(folder, template)| {
            let before = Place::parse(template).filter(|p| p.root == Token::OneDrive)?;
            let start = place.names.get(..before.names.len())?;
            let same = start
                .iter()
                .zip(&before.names)
                .all(|(a, b)| a.to_lowercase() == b.to_lowercase());
            (same && !before.names.is_empty()).then_some((*folder, before.names.len()))
        });
        let (folder, skip) = moved
            .max_by_key(|(_, len)| *len)
            .unwrap_or((KnownFolder::Documents, 0));
        let mut names = place.names[skip..].to_vec();
        if place.names.is_empty() {
            // Not the whole cloud between the documents.
            names.push("OneDrive".to_owned());
        }
        self.resolve(&Place {
            root: Token::Folder(folder),
            names,
        })
    }

    fn resolve(&self, place: &Place) -> Option<PathBuf> {
        let template = place.template()?;
        let paths = template.resolve(self.env, &ResolveContext::default());
        paths.into_iter().next()
    }
}

/// Path of `entry` in the `target_root` of its finding, not checked.
pub(crate) fn target(root: &Path, entry: &ManifestEntry) -> PathBuf {
    let mut target = root.to_path_buf();
    target.extend(names::relative(entry));
    target
}

fn missing(finding: &ManifestFinding, place: &Place) -> UnresolvedReason {
    let app = |fallback: &str| UnresolvedReason::ProgramMissing {
        app: match &finding.app {
            Some(app) => app.name.clone(),
            None => fallback.to_owned(),
        },
    };
    let is_steam_game = || {
        let app = finding.app.as_ref();
        app.is_some_and(|app| app.source_ids.contains_key(steam::STEAM))
    };
    match &place.root {
        // Its library was there; the game can be installed in another one.
        Token::Drive(_) if steam::in_library(place) && is_steam_game() => app(&finding.title),
        Token::Drive(letter) => UnresolvedReason::DriveMissing { letter: *letter },
        Token::OneDrive => UnresolvedReason::OneDriveMissing,
        Token::Steam => UnresolvedReason::ProgramMissing {
            app: "Steam".to_owned(),
        },
        Token::GameDir => app(&finding.title),
        Token::Package(name) => app(name),
        _ => UnresolvedReason::UnknownPlace,
    }
}

/// The folder a user has chosen, without `..`. `None` if it is not an absolute path to a
/// folder of a drive or of a network share.
fn chosen_folder(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Verbatim(_) | Prefix::DeviceNS(_) => return None,
                _ => out.push(component),
            },
            Component::RootDir => out.push(component),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(name) => {
                let text = name.to_string_lossy();
                if names::only_dots(&text) || text.contains(':') {
                    return None;
                }
                out.push(name);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests;
