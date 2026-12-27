//! What exists on this computer, and how much space there is (SPEC-13 §4.1, §5).

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use sk_core::fs::VolumeInfo;
use sk_core::path::{eq_ci, to_extended};
use time::OffsetDateTime;

use super::{claims, hash, PlanWarning};

/// A folder with fewer files of the plan is not listed: they are looked up one by one.
const LIST_FROM: usize = 8;
/// Allocation unit of most NTFS volumes.
const CLUSTER: u64 = 4096;
/// NTFS keeps a file up to about this size in its own record.
const TINY: u64 = 700;

/// Tells the volume of an existing folder.
pub(crate) type VolumeOf<'a> = &'a dyn Fn(&Path) -> io::Result<VolumeInfo>;

/// What is at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Existing {
    Missing,
    /// A file, or something that cannot be looked at: then nothing is known about it.
    File {
        size: Option<u64>,
        mtime: Option<OffsetDateTime>,
    },
    Folder,
    /// A link, not followed.
    Link {
        to_folder: bool,
    },
}

/// A folder that files go to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Folder {
    pub state: FolderState,
    /// Its volume, or the one it would be created on; `None` if unknown.
    volume: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FolderState {
    Exists,
    Missing,
    /// It or a folder above is a file or leads nowhere, so it cannot be created.
    Impossible,
}

struct Volume {
    root: PathBuf,
    free: u64,
    needed: u64,
}

/// Folders and volumes that were looked up.
pub(crate) struct Folders<'a> {
    volume_of: VolumeOf<'a>,
    /// Folders below a missing one are not here.
    known: HashMap<PathBuf, Folder>,
    volumes: Vec<Volume>,
}

impl<'a> Folders<'a> {
    pub fn new(volume_of: VolumeOf<'a>) -> Self {
        Self {
            volume_of,
            known: HashMap::new(),
            volumes: Vec::new(),
        }
    }

    pub fn get(&mut self, path: &Path) -> Folder {
        let mut unknown = Vec::new();
        let mut folder = None;
        for ancestor in path.ancestors().filter(|a| !a.as_os_str().is_empty()) {
            if let Some(known) = self.known.get(ancestor) {
                folder = Some(*known);
                break;
            }
            unknown.push(ancestor);
        }
        while let Some(path) = unknown.pop() {
            match folder {
                Some(above) if above.state != FolderState::Exists => break,
                above => {
                    let found = self.look_up(path, above);
                    self.known.insert(path.to_path_buf(), found);
                    folder = Some(found);
                }
            }
        }
        folder.unwrap_or(Folder {
            state: FolderState::Impossible,
            volume: None,
        })
    }

    /// Whether the drive or network share of `path` is not there.
    pub fn misses_drive(&mut self, path: &Path) -> bool {
        let root = path.ancestors().last();
        root.is_none_or(|root| self.get(root).state != FolderState::Exists)
    }

    fn look_up(&mut self, path: &Path, above: Option<Folder>) -> Folder {
        let above_volume = above.and_then(|above| above.volume);
        let (state, volume) = match examine(path) {
            Existing::Folder => match above {
                Some(_) => (FolderState::Exists, above_volume),
                None => (FolderState::Exists, self.find_volume(path)),
            },
            // A volume that is mounted in a folder looks like a link too.
            Existing::Link { to_folder: true } => (FolderState::Exists, self.find_volume(path)),
            Existing::Missing => (FolderState::Missing, above_volume),
            // No access to the folder, but maybe to what is in it.
            Existing::File { size: None, .. } => (FolderState::Exists, above_volume),
            Existing::File { .. } | Existing::Link { .. } => {
                (FolderState::Impossible, above_volume)
            }
        };
        Folder { state, volume }
    }

    fn find_volume(&mut self, path: &Path) -> Option<usize> {
        // The real path has the drive letter of a volume that is mounted in a folder too.
        let real = to_extended(path).canonicalize();
        let info = (self.volume_of)(real.as_deref().unwrap_or(path)).ok()?;
        let same = |volume: &Volume| eq_ci(&volume.root, &info.root);
        Some(self.volumes.iter().position(same).unwrap_or_else(|| {
            self.volumes.push(Volume {
                root: info.root,
                free: info.free_bytes,
                needed: 0,
            });
            self.volumes.len() - 1
        }))
    }

    /// Counts a new file in `folder`. A replaced file stays on the same volume, and the
    /// temporary file becomes the new one, so neither changes the sum (§4.3).
    pub fn add_file(&mut self, folder: Folder, size: u64) {
        let volume = folder.volume.and_then(|i| self.volumes.get_mut(i));
        if let Some(volume) = volume {
            let size = if size <= TINY {
                size
            } else {
                size.checked_next_multiple_of(CLUSTER).unwrap_or(size)
            };
            volume.needed = volume.needed.saturating_add(size);
        }
    }

    pub fn insufficient_space(self) -> impl Iterator<Item = PlanWarning> {
        self.volumes
            .into_iter()
            .filter(|volume| volume.needed > volume.free)
            .map(|volume| PlanWarning::InsufficientSpace {
                missing: volume.needed - volume.free,
                volume: volume.root,
            })
    }
}

/// What is at `path`. A file is not opened for reading.
pub(crate) fn examine(path: &Path) -> Existing {
    let path = to_extended(path);
    match fs::symlink_metadata(&path) {
        Ok(meta) => of_metadata(&meta, || path),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Existing::Missing
        }
        Err(_) => Existing::File {
            size: None,
            mtime: None,
        },
    }
}

fn of_metadata(meta: &Metadata, path: impl FnOnce() -> PathBuf) -> Existing {
    if meta.file_type().is_symlink() {
        let to_folder = fs::metadata(path()).is_ok_and(|meta| meta.is_dir());
        Existing::Link { to_folder }
    } else if meta.is_dir() {
        Existing::Folder
    } else {
        Existing::File {
            size: Some(meta.len()),
            mtime: hash::modified(meta),
        }
    }
}

/// What the wanted names are in one folder.
pub(crate) struct Listing(Option<HashMap<String, Existing>>);

impl Listing {
    /// Reads the existing folder `path` once instead of asking for every file.
    pub fn new<'n>(path: &Path, wanted: impl ExactSizeIterator<Item = &'n OsStr>) -> Self {
        if wanted.len() < LIST_FROM {
            return Self(None);
        }
        let wanted: HashSet<String> = wanted.map(folded).collect();
        let list = || -> io::Result<_> {
            let mut found = HashMap::new();
            for item in fs::read_dir(to_extended(path))? {
                let item = item?;
                let name = folded(&item.file_name());
                if wanted.contains(&name) {
                    found.insert(name, of_metadata(&item.metadata()?, || item.path()));
                }
            }
            Ok(found)
        };
        Self(list().ok())
    }

    /// What is at `path`, which is in this folder. Size and time of a file may be outdated.
    pub fn get(&self, path: &Path) -> Existing {
        let (Some(found), Some(name)) = (&self.0, path.file_name()) else {
            return examine(path);
        };
        match found.get(&folded(name)) {
            Some(existing) => *existing,
            // Maybe a short name (`LONGNA~1.TXT`), which the listing does not have.
            None if name.to_string_lossy().contains('~') => examine(path),
            None => Existing::Missing,
        }
    }
}

fn folded(name: &OsStr) -> String {
    claims::folded(&name.to_string_lossy())
}
