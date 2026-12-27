//! Places that a restore never writes to (SPEC-13 §4.2 step 4).

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use sk_core::env::{Environment, KnownFolder};
use sk_core::path::{starts_with_ci, to_extended, PathSet};

use crate::apply::is_in_old_files;
use crate::plan::BlockReason;

/// Longest path of Windows, in UTF-16 units.
const MAX_PATH: usize = 32_767;
/// Largest file of a program that is read; real ones are a few KiB.
const MAX_TEXT: u64 = 4 << 20;

/// What the mapping reads from the disk; tests have their own.
pub(crate) trait Disk {
    /// The path without links and short names (`PROGRA~1`), if it exists.
    fn canonical(&self, path: &Path) -> io::Result<PathBuf>;
    /// Content of a small text file, if it can be read.
    fn text(&self, path: &Path) -> Option<String>;
}

/// The disks of this computer.
pub(crate) struct LocalDisk;

impl Disk for LocalDisk {
    fn canonical(&self, path: &Path) -> io::Result<PathBuf> {
        to_extended(path).canonicalize()
    }

    fn text(&self, path: &Path) -> Option<String> {
        let mut bytes = Vec::new();
        let file = File::open(to_extended(path)).ok()?;
        file.take(MAX_TEXT).read_to_end(&mut bytes).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// What the disk says about a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    Yes,
    No,
    /// It cannot be told where it really is, so nothing is written there.
    Unknown,
}

/// Knows the protected folders, whatever way a path leads to them.
pub(crate) struct Guard<'a> {
    disk: &'a dyn Disk,
    /// Where a folder really is. Below one that is not found nothing is looked up.
    real: HashMap<PathBuf, (PathBuf, Found)>,
    /// Nothing gets here.
    system: PathSet,
    /// Folders of programs: only for an administrator …
    programs: PathSet,
    /// … except for launchers and games, which let every user write to their folders.
    launchers: PathSet,
}

/// Where a folder really is at this moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spot {
    /// The part that exists, without links.
    pub base: PathBuf,
    /// Names below it that do not exist, or that nobody may look up.
    pub missing: Vec<OsString>,
}

impl Spot {
    /// The whole path of the folder.
    pub fn folder(&self) -> PathBuf {
        let mut folder = self.base.clone();
        folder.extend(&self.missing);
        folder
    }
}

impl<'a> Guard<'a> {
    pub fn new(env: &Environment, disk: &'a dyn Disk) -> Self {
        let mut guard = Self {
            disk,
            real: HashMap::new(),
            system: PathSet::new(),
            programs: PathSet::new(),
            launchers: PathSet::new(),
        };
        guard.system = guard.places(env.known_folder(KnownFolder::WinDir));
        if !env.is_elevated {
            let folders = [KnownFolder::ProgramFiles, KnownFolder::ProgramFilesX86];
            let folders = folders.into_iter().filter_map(|f| env.known_folder(f));
            guard.programs = guard.places(folders);
            let launchers = env.launchers.iter().flat_map(|launcher| {
                let games = launcher.games.iter().map(|game| &game.install_dir);
                launcher.root.iter().chain(games).map(PathBuf::as_path)
            });
            let inside = guard.places(launchers);
            // One that is a folder with programs itself opens nothing.
            guard.launchers = inside
                .iter()
                .filter(|path| !guard.programs.iter().any(|p| starts_with_ci(p, path)))
                .map(Path::to_path_buf)
                .collect();
        }
        guard
    }

    /// The folders as they are written and as they really are.
    fn places<'p>(&mut self, folders: impl IntoIterator<Item = &'p Path>) -> PathSet {
        let mut places = PathSet::new();
        for folder in folders {
            places.insert(self.real_folder(folder).0);
            places.insert(folder);
        }
        places
    }

    /// Whether `path`, a folder or a file, may be written.
    pub fn check(&mut self, path: &Path, is_dir: bool) -> Result<(), BlockReason> {
        if path.as_os_str().len() > MAX_PATH
            && path.to_string_lossy().encode_utf16().count() > MAX_PATH
        {
            return Err(BlockReason::InvalidPath);
        }
        let (real, found) = match (path.parent(), path.file_name()) {
            (Some(folder), Some(name)) if !is_dir => {
                let (folder, found) = self.real_folder(folder);
                (folder.join(name), found)
            }
            _ => self.real_folder(path),
        };
        if self.is_protected(path) || self.is_protected(&real) {
            return Err(BlockReason::ProtectedLocation);
        }
        if found == Found::Unknown {
            return Err(BlockReason::InvalidPath);
        }
        Ok(())
    }

    /// Finds out where `folder` is now, and whether a file `name` in it, or the folder itself,
    /// may be written. Nothing is remembered: since the plan a folder may have become a link.
    pub fn look(&self, folder: &Path, name: Option<&OsStr>) -> Result<Spot, BlockReason> {
        self.look_with(folder, name, &|path| self.is_protected(path))
    }

    /// The same for a replaced file that a rollback takes from the folder for old files.
    pub fn look_old_file(&self, folder: &Path, name: &OsStr) -> Result<Spot, BlockReason> {
        self.look_with(folder, Some(name), &|path| self.is_system(&trimmed(path)))
    }

    fn look_with(
        &self,
        folder: &Path,
        name: Option<&OsStr>,
        is_protected: &dyn Fn(&Path) -> bool,
    ) -> Result<Spot, BlockReason> {
        let mut missing = Vec::new();
        for ancestor in folder.ancestors().filter(|a| !a.as_os_str().is_empty()) {
            match self.disk.canonical(ancestor) {
                Ok(base) => {
                    missing.reverse();
                    let spot = Spot { base, missing };
                    let with_name = |folder: PathBuf| match name {
                        Some(name) => folder.join(name),
                        None => folder,
                    };
                    let (written, real) = (folder.to_path_buf(), spot.folder());
                    let is_protected = |path| is_protected(&with_name(path));
                    return if is_protected(written) || is_protected(real) {
                        Err(BlockReason::ProtectedLocation)
                    } else {
                        Ok(spot)
                    };
                }
                Err(e) => match (e.kind(), ancestor.file_name()) {
                    (
                        ErrorKind::PermissionDenied
                        | ErrorKind::NotFound
                        | ErrorKind::NotADirectory,
                        Some(name),
                    ) => missing.push(name.to_owned()),
                    _ => break,
                },
            }
        }
        Err(BlockReason::InvalidPath)
    }

    /// Where the existing `folder` is now, without links.
    pub fn real_now(&self, folder: &Path) -> io::Result<PathBuf> {
        self.disk.canonical(folder)
    }

    /// Whether `path` is below a folder of Program Files that does not exist: its program is
    /// not installed yet.
    pub fn misses_program(&mut self, path: &Path) -> bool {
        let (real, _) = self.real_folder(path);
        if self.system.covers(&trimmed(path)) || self.system.covers(&trimmed(&real)) {
            return false;
        }
        let program = self.programs.iter().find_map(|programs| {
            let length = programs.components().count();
            let is_below = starts_with_ci(&real, programs) && real.components().count() > length;
            is_below.then(|| real.components().take(length + 1).collect::<PathBuf>())
        });
        program.is_some_and(|program| self.real_folder(&program).1 == Found::No)
    }

    fn is_protected(&self, path: &Path) -> bool {
        let path = trimmed(path);
        is_in_old_files(&path) || self.is_system(&path)
    }

    fn is_system(&self, path: &Path) -> bool {
        self.system.covers(path) || (self.programs.covers(path) && !self.launchers.covers(path))
    }

    /// `path` with its folder as it really is.
    pub fn real(&mut self, path: &Path) -> PathBuf {
        match (path.parent(), path.file_name()) {
            (Some(folder), Some(name)) => self.real_folder(folder).0.join(name),
            _ => path.to_path_buf(),
        }
    }

    /// `folder` with the part that exists replaced by its real path.
    fn real_folder(&mut self, folder: &Path) -> (PathBuf, Found) {
        let mut unknown = Vec::new();
        let mut real = PathBuf::new();
        let mut found = Found::Yes;
        for ancestor in folder.ancestors().filter(|a| !a.as_os_str().is_empty()) {
            if let Some(known) = self.real.get(ancestor) {
                (real, found) = known.clone();
                break;
            }
            unknown.push(ancestor);
        }
        while let Some(path) = unknown.pop() {
            let lexical = match path.file_name() {
                Some(name) => real.join(name),
                None => path.to_path_buf(),
            };
            if found != Found::Yes {
                real = lexical;
                continue;
            }
            (real, found) = match self.disk.canonical(path) {
                Ok(canonical) => (canonical, Found::Yes),
                Err(e) => match e.kind() {
                    // It is there, and what is in it may be readable.
                    ErrorKind::PermissionDenied => (lexical, Found::Yes),
                    ErrorKind::NotFound | ErrorKind::NotADirectory => (lexical, Found::No),
                    _ => (lexical, Found::Unknown),
                },
            };
            self.real.insert(path.to_path_buf(), (real.clone(), found));
        }
        (real, found)
    }
}

/// The path as Windows reads it without the `\\?\` prefix: no dots and spaces at the end of
/// a name.
fn trimmed(path: &Path) -> PathBuf {
    path.components()
        .map(|component| match component {
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                PathBuf::from(name.trim_end_matches(['.', ' ']))
            }
            other => PathBuf::from(other.as_os_str()),
        })
        .collect()
}
