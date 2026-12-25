//! Files and folders the session created itself. Nothing else is ever removed.

use std::ffi::OsString;
use std::fs::{self, File, Metadata, OpenOptions, Permissions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use sk_core::env::Environment;
use sk_core::events::{Event, EventSink, LogLevel};
use sk_core::path::to_extended;

use crate::files::{path_template, without_user_name};
use crate::sink::not_replaceable;

/// Pauses between attempts: an antivirus may still read a new file. Short, because a
/// cancelled backup must end within a second (FR-10-08).
pub(super) const PAUSES_MS: [u64; 3] = [30, 70, 150];

/// The files that tell a `.partial` folder of ours, in the order of removal: whatever is left
/// after an interrupted removal is still recognized (`stale_partials`, §4.6).
pub(crate) const MARKERS: [&str; 2] = ["manifest.json", "entries.jsonl"];

/// What an [`Owned`] path is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    /// Removed with everything in it, [`MARKERS`] last; links in it are removed, not
    /// followed.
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
    /// It is open, see [`Owned::hold`].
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

    /// Keeps it open until it is removed, so that nobody can delete it or put another one in
    /// its place. Windows only. Files that are open anyway and the `.partial` folder, which
    /// holds the open journal, need no such thing.
    pub fn hold(mut self) -> Self {
        self.held = open_held(&self.path).ok();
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
                self.held = open_held(&self.path).ok();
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

/// Opens a file or a folder, not what a link points to, so that it cannot be renamed or
/// deleted on Windows.
fn open_held(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
    }
    not_replaceable(&mut options).open(to_extended(path))
}

/// Holds the folder `path`; an error if it is a link by now.
fn hold_folder(path: &Path) -> io::Result<File> {
    let held = open_held(path)?;
    check_folder(path, Some(&held))?;
    Ok(held)
}

/// Fails with `NotADirectory` if the folder `path`, open as `held`, is a link by now: while it
/// is empty, another program can turn it into one although it is held. A tiny window between
/// this check and what follows it remains.
fn check_folder(path: &Path, held: Option<&File>) -> io::Result<()> {
    let meta = match held {
        // It is asked again every time.
        Some(held) if cfg!(windows) => held
            .metadata()
            .map_err(|e| io::Error::new(ErrorKind::NotADirectory, e))?,
        _ => fs::symlink_metadata(path)?,
    };
    // Not true for links.
    if meta.is_dir() {
        Ok(())
    } else {
        Err(ErrorKind::NotADirectory.into())
    }
}

/// Removes a path created by the session; one that is already gone is fine, but not if
/// its folder is gone too: then the drive was removed with the path on it.
pub(crate) fn remove(path: &Path, kind: Kind) -> io::Result<()> {
    let extended = to_extended(path);
    let removed = match kind {
        Kind::File => with_pauses(&[], || remove_readonly(&extended, |p| fs::remove_file(p))),
        Kind::Folder => match fs::symlink_metadata(&extended) {
            Ok(meta) if meta.is_symlink() => {
                with_pauses(&[], || remove_link(&extended, &|| Ok(())))
            }
            Ok(_) => remove_folder(&extended),
            Err(e) => Err(e),
        },
    };
    let Err(e) = removed else { return Ok(()) };
    let gone = fs::symlink_metadata(&extended).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    let folder_exists = || path.parent().is_some_and(|p| to_extended(p).is_dir());
    // Not if it was turned into a link: then its content is elsewhere.
    if gone && e.kind() != ErrorKind::NotADirectory && folder_exists() {
        Ok(())
    } else {
        Err(e)
    }
}

/// Tries again after a failure: an antivirus may read a file for a moment. Not after
/// `NotFound`, `NotADirectory` (see [`check_folder`]) and the errors in `last`.
pub(crate) fn with_pauses<T>(
    last: &[ErrorKind],
    mut attempt: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let is_last = |e: &io::Error| {
        matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
            || last.contains(&e.kind())
    };
    let mut pauses = PAUSES_MS.iter();
    loop {
        match (attempt(), pauses.next()) {
            (Err(e), Some(ms)) if !is_last(&e) => sleep(Duration::from_millis(*ms)),
            (result, _) => return result,
        }
    }
}

/// Removes the folder `path`, which is not a link, with everything in it.
fn remove_folder(path: &Path) -> io::Result<()> {
    // Nobody can put another one in its place while it is held.
    let held = with_pauses(&[], || hold_folder(path))?;
    remove_contents(path, Some(&held))?;
    remove_empty(path, Some(held))
}

/// Removes the folder `path`, open as `held`, but never with content: what has appeared in it
/// stays. An error if it is a link by now.
pub(crate) fn remove_empty(path: &Path, held: Option<File>) -> io::Result<()> {
    check_folder(path, held.as_ref())?;
    drop(held);
    with_pauses(&[], || {
        remove_readonly(path, |p| {
            check_folder(p, None)?;
            fs::remove_dir(p)
        })
    })
}

/// Removes everything in the folder `path`, open as `held`: [`MARKERS`] last and only
/// if the rest is gone. An entry that cannot be removed does not save the others, they may
/// hold keys; but in a subfolder removal stops at the first error. The rest of it can be
/// removed later: the markers are still there. Returns the first error.
/// Stops at once if the folder turns out to be a link.
pub(crate) fn remove_contents(path: &Path, held: Option<&File>) -> io::Result<()> {
    let check = || check_folder(path, held);
    let marker = |name: &OsString| {
        let name = name.to_string_lossy();
        MARKERS.iter().position(|m| name.eq_ignore_ascii_case(m))
    };
    // Listed only once and before anything is removed: what appears here later stays.
    let (mut markers, others): (Vec<_>, Vec<_>) = with_pauses(&[], || names(path))?
        .into_iter()
        .partition(|name| marker(name).is_some());
    // "Not empty" means that something has appeared in a subfolder, see above.
    with_pauses(&[ErrorKind::DirectoryNotEmpty], || {
        let mut result = Ok(());
        for name in &others {
            match remove_entry(&path.join(name), &check) {
                Err(e) if e.kind() == ErrorKind::NotADirectory => return Err(e),
                removed => result = result.and(removed),
            }
        }
        result
    })?;
    // A removed file may be listed until an antivirus closes it.
    with_pauses(&[], || {
        if names(path)?.iter().all(|name| marker(name).is_some()) {
            Ok(())
        } else {
            Err(ErrorKind::DirectoryNotEmpty.into())
        }
    })?;
    markers.sort_by_key(marker);
    with_pauses(&[ErrorKind::DirectoryNotEmpty], || {
        markers
            .iter()
            .try_for_each(|name| remove_entry(&path.join(name), &check))
    })
}

/// The names in the folder `path`.
fn names(path: &Path) -> io::Result<Vec<OsString>> {
    fs::read_dir(path)?.map(|e| Ok(e?.file_name())).collect()
}

/// Removes a file, a link or a folder with everything in it; one that is gone is fine.
/// `check` is called before every attempt to remove it, see [`check_folder`].
fn remove_entry(path: &Path, check: &dyn Fn() -> io::Result<()>) -> io::Result<()> {
    check()?;
    let removed = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_symlink() => remove_link(path, check),
        Ok(meta) if meta.is_dir() => remove_subfolder(path, check),
        Ok(_) => remove_readonly(path, |p| {
            check()?;
            fs::remove_file(p)
        }),
        Err(e) => Err(e),
    };
    match removed {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

/// Removes a folder with `std` only: a walk of our own could be led to other folders by a
/// link that somebody puts in it during the removal.
fn remove_subfolder(path: &Path, check: &dyn Fn() -> io::Result<()>) -> io::Result<()> {
    check()?;
    let Err(e) = fs::remove_dir_all(path) else {
        return Ok(());
    };
    if e.kind() != ErrorKind::PermissionDenied {
        return Err(e);
    }
    // Some file systems do not remove what is read-only.
    check()?;
    let cleared = clear_readonly_below(path);
    if cleared.is_empty() {
        return Err(e);
    }
    // Nothing is restored after this: the paths may lead elsewhere.
    check()?;
    fs::remove_dir_all(path).inspect_err(|_| {
        for (path, original) in cleared.into_iter().rev() {
            restore_readonly(&path, original);
        }
    })
}

/// Makes the folder `path` and everything in it writable and returns the permissions that were
/// changed. Links are left alone. It removes nothing: a link put in the way at the wrong moment
/// can at most cost a file elsewhere this attribute.
fn clear_readonly_below(path: &Path) -> Vec<(PathBuf, Permissions)> {
    let mut cleared = Vec::new();
    let mut rest = vec![path.to_owned()];
    while let Some(path) = rest.pop() {
        // Whatever fails here shows when the folder is removed.
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_symlink() {
            continue;
        }
        if let Ok(true) = clear_readonly(&path, &meta) {
            cleared.push((path.clone(), meta.permissions()));
        }
        if meta.is_dir() {
            rest.extend(
                names(&path)
                    .unwrap_or_default()
                    .iter()
                    .map(|n| path.join(n)),
            );
        }
    }
    cleared
}

/// Removes a link, never what it points to.
fn remove_link(path: &Path, check: &dyn Fn() -> io::Result<()>) -> io::Result<()> {
    check()?;
    fs::remove_file(path).or_else(|e| {
        check()?;
        // For a junction or another link to a folder.
        fs::remove_dir(path).map_err(|second| match second.kind() {
            // It is a link to a file.
            ErrorKind::NotADirectory => e,
            _ => second,
        })
    })
}

/// Calls `remove`; if it is not permitted for a read-only file or folder, again without that
/// attribute. It gets the attribute back if it cannot be removed: a hard link shares the attribute
/// with a file that is not ours.
pub(crate) fn remove_readonly(
    path: &Path,
    remove: impl Fn(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let Err(e) = remove(path) else { return Ok(()) };
    if e.kind() != ErrorKind::PermissionDenied {
        return Err(e);
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Err(e);
    };
    if !clear_readonly(path, &meta)? {
        return Err(e);
    }
    remove(path).inspect_err(|e| {
        // Otherwise the path may lead elsewhere, see `check_folder`.
        if e.kind() != ErrorKind::NotADirectory {
            restore_readonly(path, meta.permissions());
        }
    })
}

/// Clears "read-only", on Windows only this attribute; whether it was set. Not for links.
fn clear_readonly(path: &Path, meta: &Metadata) -> io::Result<bool> {
    let mut permissions = meta.permissions();
    if meta.is_symlink() || !permissions.readonly() {
        return Ok(false);
    }
    // Elsewhere it matters only for a moment.
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(path, permissions)?;
    Ok(true)
}

/// Undoes [`clear_readonly`], as far as `path` is still there.
fn restore_readonly(path: &Path, original: Permissions) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_symlink() {
        return;
    }
    let permissions = if cfg!(windows) {
        // Nothing but this attribute, whatever the path is by now.
        let mut permissions = meta.permissions();
        permissions.set_readonly(true);
        permissions
    } else {
        original
    };
    let _ = fs::set_permissions(path, permissions);
}

#[cfg(all(test, windows))]
#[path = "owned_win_tests.rs"]
mod win_tests;
