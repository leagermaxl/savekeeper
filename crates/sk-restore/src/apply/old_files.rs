//! `.savekeeper-restore-backup`: where the replaced files go (SPEC-13 §4.3). The program never
//! deletes this folder.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf, Prefix};

use sk_core::path::{eq_ci, to_extended};

use crate::plan::folders::VolumeOf;

/// Name of the folder, in the profile or in the root of another volume.
pub(crate) const OLD_FILES: &str = ".savekeeper-restore-backup";
/// Folders with one time that are tried.
const MAX_FOLDERS: u32 = 1000;

/// Creates one folder; an existing one is an error.
pub(super) type CreateDir<'a> = &'a dyn Fn(&Path) -> io::Result<()>;

/// The folders of one restore.
pub(super) struct OldFiles<'a> {
    volume_of: VolumeOf<'a>,
    create_dir: CreateDir<'a>,
    home: Option<PathBuf>,
    /// Name of the folder of this restore: its start.
    stamp: String,
    /// Volumes with their folders.
    folders: Vec<(PathBuf, PathBuf)>,
}

impl<'a> OldFiles<'a> {
    pub fn new(
        volume_of: VolumeOf<'a>,
        create_dir: CreateDir<'a>,
        home: Option<&Path>,
        stamp: String,
    ) -> Self {
        Self {
            volume_of,
            create_dir,
            home: home.map(Path::to_path_buf),
            stamp,
            folders: Vec::new(),
        }
    }

    /// The folders that exist, in the order of their use.
    pub fn folders(&self) -> impl Iterator<Item = &Path> {
        self.folders.iter().map(|(_, folder)| folder.as_path())
    }

    /// A path for the file `real`, a real path, on the same volume and with the same name. Its
    /// folders are created; it has no links.
    pub fn place(&mut self, real: &Path) -> io::Result<PathBuf> {
        let folder = real.parent().unwrap_or(real);
        let volume = (self.volume_of)(folder)?.root;
        let known = self.folders.iter().find(|(root, _)| eq_ci(root, &volume));
        let old_files = match known {
            Some((_, folder)) => folder.clone(),
            None => {
                let folder = self.create(&volume)?;
                self.folders.push((volume, folder.clone()));
                folder
            }
        };
        let relative = relative(real);
        let mut path = old_files;
        for name in relative.parent().into_iter().flat_map(Path::iter) {
            path.push(name);
            self.create_missing(&path)?;
        }
        path.extend(relative.file_name());
        Ok(path)
    }

    fn create_missing(&self, folder: &Path) -> io::Result<()> {
        match (self.create_dir)(folder) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
            result => result,
        }
    }

    /// Creates a new folder for the volume; the result has no links.
    fn create(&self, volume: &Path) -> io::Result<PathBuf> {
        let home = self.home.as_deref().and_then(|home| {
            let home = to_extended(home).canonicalize().ok()?;
            let is_same = eq_ci(&(self.volume_of)(&home).ok()?.root, volume);
            is_same.then_some(home)
        });
        let base = home.unwrap_or_else(|| volume.to_path_buf()).join(OLD_FILES);
        self.create_missing(&base)?;
        // A link would lead the old files to another place.
        if !fs::symlink_metadata(to_extended(&base))?.is_dir() {
            return Err(ErrorKind::NotADirectory.into());
        }
        for number in 1..=MAX_FOLDERS {
            let folder = base.join(match number {
                1 => self.stamp.clone(),
                number => format!("{}-{number}", self.stamp),
            });
            match (self.create_dir)(&folder) {
                Ok(()) => return to_extended(&folder).canonicalize(),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }
}

/// `C:\Users\max\a.txt` → `C\Users\max\a.txt`, so that no two files get one place.
fn relative(real: &Path) -> PathBuf {
    let mut relative = PathBuf::new();
    for component in real.components() {
        match component {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                    relative.push(char::from(letter).to_ascii_uppercase().to_string());
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    relative.extend(["UNC".as_ref(), server, share]);
                }
                Prefix::Verbatim(name) | Prefix::DeviceNS(name) => relative.push(name),
            },
            Component::Normal(name) => relative.push(name),
            Component::RootDir | Component::CurDir | Component::ParentDir => {}
        }
    }
    relative
}

/// `path` without the `\\?\` prefix, for the journal and for the user. File access goes through
/// [`to_extended`], which puts it back.
pub(crate) fn plain(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    match text.strip_prefix(r"\\?\") {
        // Not a volume without a letter: `\\?\Volume{…}\`.
        Some(local) if local.as_bytes().get(1) == Some(&b':') => PathBuf::from(local),
        _ => path.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn relative_paths() {
        for (path, expected) in [
            (r"\\?\c:\Users\max\a.", r"C\Users\max\a."),
            (r"D:\a", r"D\a"),
            (r"\\?\UNC\nas\share\x\a", r"UNC\nas\share\x\a"),
            (r"\\nas\share\a", r"UNC\nas\share\a"),
            (r"\\?\Volume{0-1}\a", r"Volume{0-1}\a"),
        ] {
            assert_eq!(relative(Path::new(path)), Path::new(expected));
        }
    }

    #[test]
    fn plain_paths() {
        for (path, expected) in [
            (r"\\?\C:\Users\a.", r"C:\Users\a."),
            (r"\\?\UNC\nas\share\a", r"\\nas\share\a"),
            (r"\\?\Volume{0-1}\a", r"\\?\Volume{0-1}\a"),
            (r"C:\a", r"C:\a"),
        ] {
            assert_eq!(plain(Path::new(path)).as_os_str(), expected);
        }
    }
}
