//! Files and folders the session created itself. Nothing else is ever removed.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use sk_core::env::Environment;
use sk_core::events::{Event, EventSink, LogLevel};
use sk_core::fs::set_attributes;
use sk_core::path::to_extended;

use crate::files::{path_template, without_user_name};
use crate::sink::not_replaceable;

/// Pauses between attempts: an antivirus may still read a new file. Short, because a
/// cancelled backup must end within a second (FR-10-08).
pub(super) const PAUSES_MS: [u64; 3] = [30, 70, 150];

/// What an [`Owned`] path is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    File,
    /// Removed with everything in it; links in it are removed, not followed.
    Folder,
}

/// A file or a folder created by the session; removed on drop unless kept, also when
/// the backup is dropped half way.
#[derive(Debug)]
pub(super) struct Owned {
    path: PathBuf,
    kind: Kind,
    /// The path as a template without the user name, for events and the manifest.
    shown: String,
    /// Open folder, see [`Owned::hold`].
    held: Option<File>,
    events: EventSink,
    remove_on_drop: bool,
}

impl Owned {
    /// Takes over `path`, which the caller has just created.
    pub fn new(path: PathBuf, kind: Kind, env: &Environment, events: &EventSink) -> Self {
        Self {
            shown: without_user_name(path_template(&path, env).as_str(), env),
            held: None,
            path,
            kind,
            events: events.clone(),
            remove_on_drop: true,
        }
    }

    /// Keeps the folder open until it is removed, so that nobody can put another one in
    /// its place. Windows only. Files and the `.partial` folder, which holds the open
    /// journal, need no such thing.
    pub fn hold(mut self) -> Self {
        self.held = open_folder(&self.path);
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The path for events and the manifest, without the user name.
    pub fn shown(&self) -> &str {
        &self.shown
    }

    /// Leaves it on the disk when the session ends.
    pub fn keep(&mut self) {
        self.remove_on_drop = false;
    }

    /// Removes it now. The caller reports a failure, so it is not tried again on drop.
    pub fn remove(&mut self) -> io::Result<()> {
        self.keep();
        self.try_remove()
    }

    /// Removes it now; after a failure it is tried again on drop.
    pub fn try_remove(&mut self) -> io::Result<()> {
        let held = self.held.take().is_some();
        if let Err(e) = remove(&self.path, self.kind) {
            if held {
                self.held = open_folder(&self.path);
            }
            return Err(e);
        }
        self.keep();
        Ok(())
    }

    /// Tells the user that it is left on the disk.
    pub fn report(&self, e: &io::Error) {
        // Nobody listening is not an error.
        let _ = self.events.send(Event::Log {
            level: LogLevel::Error,
            message: format!(
                "temporary files of the backup are left, delete them: {}: {e}",
                self.shown
            ),
        });
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if !self.remove_on_drop {
            return;
        }
        if let Err(e) = self.try_remove() {
            self.report(&e);
        }
    }
}

/// Opens a folder so that it cannot be renamed or deleted; `None` if that is impossible.
fn open_folder(path: &Path) -> Option<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
    }
    not_replaceable(&mut options).open(to_extended(path)).ok()
}

/// Removes a path created by the session; one that is already gone is fine, but not if
/// its folder is gone too: then the drive was removed with the path on it.
pub(super) fn remove(path: &Path, kind: Kind) -> io::Result<()> {
    let extended = to_extended(path);
    let mut pauses = PAUSES_MS.iter();
    loop {
        let removed = match kind {
            Kind::File => fs::remove_file(&extended),
            Kind::Folder => fs::remove_dir_all(&extended).or_else(|_| {
                // Not every file system lets read-only files go.
                clear_readonly(&extended);
                fs::remove_dir_all(&extended)
            }),
        };
        let Err(e) = removed else { return Ok(()) };
        let gone = fs::symlink_metadata(&extended).is_err_and(|e| e.kind() == ErrorKind::NotFound);
        if gone {
            let folder_exists = path.parent().is_some_and(|p| to_extended(p).is_dir());
            return if folder_exists { Ok(()) } else { Err(e) };
        }
        match pauses.next() {
            Some(ms) => sleep(Duration::from_millis(*ms)),
            None => return Err(e),
        }
    }
}

/// Clears the attributes saved with the files of a `dir` backup below `folder`.
fn clear_readonly(folder: &Path) {
    // A link is not a folder here, so nothing outside is touched.
    let is_folder = |path: &Path| fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
    if !is_folder(folder) {
        return;
    }
    let _ = set_attributes(folder, 0);
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => clear_readonly(&entry.path()),
            Ok(kind) if kind.is_file() => {
                let _ = set_attributes(&entry.path(), 0);
            }
            _ => {}
        }
    }
}
