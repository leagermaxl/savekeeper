//! `restores/<restore_id>/work`: files that exist only while another program reads them.
//!
//! A Wi-Fi profile may have a password in clear text. Its copy exists only while `netsh` runs,
//! usually less than a second, and Windows is asked to keep it out of the disk. If SaveKeeper is
//! ended in the middle, [`remove_leftovers`] of the next restore deletes it.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use sk_core::path::to_extended;
use uuid::Uuid;

use super::super::journal::RESTORES;
use super::super::old_files::plain;
use super::super::registry::files::{check_length, hold, read_all};

const NAME: &str = "work";
/// Open as long as `work` is in use; the system deletes it, also after a crash.
const LOCK: &str = "work.lock";

/// The folder. It is created when it is needed, and removed with everything in it by
/// [`remove`](Self::remove) or on drop.
pub(in crate::apply) struct Work {
    /// `restores/<restore_id>`.
    parent: PathBuf,
    /// Real path of the folder, with its lock.
    open: Option<(PathBuf, File)>,
}

impl Work {
    pub fn new(data_dir: &Path, restore: Uuid) -> Self {
        Self {
            parent: data_dir.join(RESTORES).join(restore.to_string()),
            open: None,
        }
    }

    /// The real path of the folder, without links and `\\?\`: the elevation helper takes no
    /// other (SPEC-14 §4.5).
    pub fn folder(&mut self) -> io::Result<&Path> {
        if self.open.is_none() {
            fs::create_dir_all(to_extended(&self.parent))?;
            let lock = lock(&self.parent)?;
            let path = self.parent.join(NAME);
            fs::create_dir(to_extended(&path))?;
            let real = fs::canonicalize(to_extended(&path))?;
            self.open = Some((plain(&real), lock));
        }
        match &self.open {
            Some((path, _)) => Ok(path),
            None => Err(ErrorKind::NotFound.into()),
        }
    }

    /// A new file `name` with this content. Nobody can change it until it is dropped, then it
    /// is deleted.
    pub fn file(&mut self, name: &str, content: &[u8]) -> io::Result<WorkFile> {
        let path = self.folder()?.join(name);
        check_length(&path)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            /// The content stays in the memory if there is enough.
            const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
            options.attributes(FILE_ATTRIBUTE_TEMPORARY);
        }
        let mut file = options.open(to_extended(&path))?;
        // From here on the file is deleted, whatever happens.
        let mut created = WorkFile { path, held: None };
        file.write_all(content)?;
        drop(file);
        let mut held = hold(&created.path)?;
        if read_all(&mut held)? != content {
            return Err(io::Error::other("the file was changed"));
        }
        created.held = Some(held);
        Ok(created)
    }

    /// A new folder `name` for a program that writes there; [`remove_dir`] removes it.
    pub fn subfolder(&mut self, name: &str) -> io::Result<PathBuf> {
        let path = self.folder()?.join(name);
        fs::create_dir(to_extended(&path))?;
        Ok(path)
    }

    /// Removes the folder.
    pub fn remove(&mut self) -> io::Result<()> {
        let Some((path, lock)) = self.open.take() else {
            return Ok(());
        };
        let result = remove_dir(&path);
        drop(lock);
        // Only if the registry step has nothing in it.
        let _ = fs::remove_dir(to_extended(&self.parent));
        result
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = self.remove();
    }
}

/// A file in [`Work`].
pub(in crate::apply) struct WorkFile {
    path: PathBuf,
    held: Option<File>,
}

impl WorkFile {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Deletes the file.
    pub fn remove(mut self) -> io::Result<()> {
        self.delete()
    }

    fn delete(&mut self) -> io::Result<()> {
        self.held = None;
        match fs::remove_file(to_extended(&self.path)) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

impl Drop for WorkFile {
    fn drop(&mut self) {
        // The folder is removed later, too.
        let _ = self.delete();
    }
}

/// Removes a folder with everything in it. Links in it are removed, not followed.
pub(in crate::apply) fn remove_dir(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(to_extended(path)) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Removes the work folders of restores that were ended in the middle. One that is in use stays.
pub(in crate::apply) fn remove_leftovers(data_dir: &Path) {
    let Ok(restores) = fs::read_dir(to_extended(&data_dir.join(RESTORES))) else {
        return;
    };
    for restore in restores.flatten() {
        let is_restore = restore
            .file_name()
            .to_str()
            .is_some_and(|name| Uuid::parse_str(name).is_ok());
        // Not through a link: the metadata of an entry are its own.
        let is_dir = |meta: io::Result<fs::Metadata>| meta.is_ok_and(|meta| meta.is_dir());
        let folder = restore.path();
        let work = folder.join(NAME);
        if !is_restore || !is_dir(restore.metadata()) || !is_dir(fs::symlink_metadata(&work)) {
            continue;
        }
        if let Ok(lock) = lock(&folder) {
            // What is left is tried again by the next restore.
            let _ = remove_dir(&work);
            drop(lock);
            let _ = fs::remove_dir(&folder);
        }
    }
}

/// Fails if another process has the lock.
fn lock(folder: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const DELETE: u32 = 0x0001_0000;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        options
            .access_mode(GENERIC_WRITE | DELETE)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    }
    options.open(to_extended(&folder.join(LOCK)))
}
