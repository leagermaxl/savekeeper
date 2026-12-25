//! What interrupted backups left on the disk (SPEC-10 §4.6, §5): finding and removing it.
//!
//! [`remove_stale_partial`] is the only code that deletes something by a path from the
//! caller, so it trusts nothing: the path is checked again with the rule of
//! [`stale_partials`] while it is open and cannot be replaced, and no link is followed.

use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use sk_core::fs::{cloud_state, CloudState};
use sk_core::path::to_extended;
use time::OffsetDateTime;

use crate::error::BackupError;
use crate::session::{is_temp_name, remove_contents, remove_empty, remove_own, OwnKind, MARKERS};
use crate::types::EstimateWarning;
use crate::BackupManifest;

const MANIFEST: &str = MARKERS[0];
/// The journal of a `dir` backup.
const JOURNAL: &str = MARKERS[1];
/// The folders at the top level of a `dir` backup (§4.2).
const FOLDERS: [&str; 4] = ["files", "registry", "system", "logs"];
/// The files there.
const FILES: [&str; 4] = [MANIFEST, JOURNAL, "report.html", "README.txt"];
/// What Explorer puts into folders.
const EXPLORER_FILES: [&str; 2] = ["desktop.ini", "Thumbs.db"];

/// An unfinished backup found by [`stale_partials`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StalePartial {
    /// Its path.
    pub path: PathBuf,
    /// Its modification time.
    pub modified: Option<OffsetDateTime>,
    /// Size of a file; `None` for a folder, which could take long to walk.
    pub bytes: Option<u64>,
}

impl From<StalePartial> for EstimateWarning {
    fn from(stale: StalePartial) -> Self {
        Self::StalePartial {
            path: stale.path,
            modified: stale.modified,
            bytes: stale.bytes,
        }
    }
}

/// Kind of a leftover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leftover {
    /// `*.zip.partial`, with `*.zip.partial.entries.jsonl` next to it.
    Zip,
    /// `*.zip.age.partial`, with nothing of its own next to it: the plain `*.zip.partial`
    /// is a leftover itself.
    EncryptedZip,
    /// A `dir` backup or a temporary folder.
    Folder,
}

/// What interrupted backups left in `dir`, by name: files `*.zip.partial` and
/// `*.zip.age.partial`, folders `*.partial` with a `dir` backup, and temporary folders of a
/// crashed backup, which may hold Wi-Fi keys. A folder with anything in it that is not ours
/// is not listed, nor is a link (SPEC-10 §4.6).
///
/// [`estimate`](crate::estimate()) looks only into the target folder; such a temporary
/// folder may also be in the data folder (SPEC-10 §4.3).
pub fn stale_partials(dir: &Path) -> Vec<StalePartial> {
    let Ok(entries) = fs::read_dir(to_extended(dir)) else {
        return Vec::new();
    };
    let mut found: Vec<StalePartial> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            // Of a link, those of the link itself.
            let meta = entry.metadata().ok()?;
            leftover(&entry.path(), &meta)?;
            Some(StalePartial {
                path: dir.join(entry.file_name()),
                modified: meta.modified().ok().map(OffsetDateTime::from),
                bytes: meta.is_file().then_some(meta.len()),
            })
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// The rule: what `path` is, if an interrupted backup leaves such things. `meta` is that of
/// `path` itself, so a link is never one.
fn leftover(path: &Path, meta: &Metadata) -> Option<Leftover> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if meta.is_file() {
        if name.ends_with(".zip.partial") {
            Some(Leftover::Zip)
        } else if name.ends_with(".zip.age.partial") {
            Some(Leftover::EncryptedZip)
        } else {
            None
        }
    } else if meta.is_dir() && name.ends_with(".partial") {
        is_own_folder(path, is_temp_name(&name)).then_some(Leftover::Folder)
    } else {
        None
    }
}

/// Whether the folder has nothing but what a session puts there: a `dir` backup or, if its
/// name is that of a temporary folder, the files of one. `false` if it cannot be listed.
fn is_own_folder(folder: &Path, may_be_temp: bool) -> bool {
    let is_one_of = |name: &str, names: &[&str]| names.iter().any(|n| name.eq_ignore_ascii_case(n));
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    let (mut may_be_backup, mut may_be_temp) = (true, may_be_temp);
    let (mut has_journal, mut has_manifest, mut has_temp) = (false, false, false);
    for entry in entries {
        let Ok((name, kind)) = entry.and_then(|e| Ok((e.file_name(), e.file_type()?))) else {
            return false;
        };
        let name = name.to_string_lossy();
        // Of a link both are false.
        let (is_file, is_folder) = (kind.is_file(), kind.is_dir());
        if is_file && is_one_of(&name, &EXPLORER_FILES) {
            continue;
        }
        may_be_backup &=
            is_file && is_one_of(&name, &FILES) || is_folder && is_one_of(&name, &FOLDERS);
        has_journal |= is_one_of(&name, &[JOURNAL]);
        has_manifest |= is_one_of(&name, &[MANIFEST]);
        may_be_temp &= is_file && is_temp_reg_file(&name) || is_folder && is_exports_folder(&name);
        has_temp = true;
        if !may_be_backup && !may_be_temp {
            return false;
        }
    }
    let is_backup =
        may_be_backup && (has_journal || has_manifest && is_own_manifest(&folder.join(MANIFEST)));
    is_backup || may_be_temp && has_temp
}

/// `exports`, `exports-2`, … of the export phase.
fn is_exports_folder(name: &str) -> bool {
    name.strip_prefix("exports").is_some_and(is_number_suffix)
}

/// `<FindingId>.reg`, `<FindingId>-2.reg`, … of the registry phase.
fn is_temp_reg_file(name: &str) -> bool {
    const ID_CHARS: usize = 16;
    let id_and_suffix = name
        .strip_suffix(".reg")
        .and_then(|stem| stem.split_at_checked(ID_CHARS));
    id_and_suffix.is_some_and(|(id, suffix)| {
        id.bytes().all(|b| b.is_ascii_hexdigit()) && is_number_suffix(suffix)
    })
}

/// Nothing or `-<N>`.
fn is_number_suffix(suffix: &str) -> bool {
    suffix.is_empty()
        || suffix
            .strip_prefix('-')
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()) && n.parse::<u32>().is_ok())
}

/// Whether the file is a whole `manifest.json` as a session writes it: compact, the field
/// `format` first. Only its two ends are read, because it can be large.
fn is_own_manifest(path: &Path) -> bool {
    let start = format!(r#"{{"format":"{}","#, BackupManifest::FORMAT);
    let read_ends = || -> io::Result<(Vec<u8>, [u8; 1])> {
        // Reading it would download it.
        if cloud_state(path)? == CloudState::CloudOnly {
            return Err(ErrorKind::Unsupported.into());
        }
        let mut file = File::open(path)?;
        let mut first = vec![0; start.len()];
        file.read_exact(&mut first)?;
        let mut last = [0];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        Ok((first, last))
    };
    read_ends().is_ok_and(|(first, last)| first == start.as_bytes() && last == *b"}")
}

/// Deletes one path of [`stale_partials`] for good, together with the list of saved files
/// `<name>.zip.partial.entries.jsonl` next to it (SPEC-10 §4.6).
///
/// Anything else is refused with [`BackupError::NotStalePartial`] and nothing is deleted:
/// another name or type, a folder without our files or with any other, a link, a path that is
/// relative or has `.` or `..`. Links inside a folder are removed, but what
/// they point to stays.
///
/// If it cannot be deleted, wholly or in part, the error is [`BackupError::Cleanup`] with
/// what is left; it can be tried again. So it is, with nothing deleted, for the files that a
/// running backup, also of another process or PC, holds open (Windows only). It does not hold
/// them all the time: between closing the finished container and giving it its final name
/// nothing protects it. So do not call this while a backup runs.
pub fn remove_stale_partial(path: &Path) -> Result<(), BackupError> {
    let refused = || BackupError::NotStalePartial {
        path: path.to_path_buf(),
    };
    if !is_plain_path(path) {
        return Err(refused());
    }
    let target = to_extended(path);
    let failed = |source| {
        let mut paths = vec![path.to_path_buf()];
        paths.extend(with_suffix(path, "", ".entries.jsonl"));
        paths.retain(|p| fs::symlink_metadata(to_extended(p)).is_ok());
        BackupError::Cleanup {
            paths,
            source,
            cause: None,
        }
    };

    let kind = match fs::symlink_metadata(&target) {
        Ok(meta) => leftover(&target, &meta).ok_or_else(refused)?,
        Err(e) if e.kind() == ErrorKind::NotFound => return Err(refused()),
        Err(e) => return Err(failed(e)),
    };
    // From here on it stays the same file or folder.
    let held = hold(&target).map_err(failed)?;
    if leftover(&target, &held.meta) != Some(kind) {
        return Err(refused());
    }
    match kind {
        Leftover::Zip => remove_zip(&target, held),
        Leftover::EncryptedZip => remove_encrypted(&target, held),
        Leftover::Folder => remove_folder(&target, held),
    }
    .map_err(failed)
}

/// Whether `path` is absolute and means what it says: no `.`, `..`, stream (`a:b`) or
/// device, no separator at the end.
fn is_plain_path(path: &Path) -> bool {
    let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let text = path.as_os_str().to_string_lossy();
    let is_valid = |name: &str| {
        !(cfg!(windows)
            && name
                .chars()
                .any(|c| c.is_control() || r#"<>:"/|?*"#.contains(c)))
    };
    path.is_absolute()
        && !text.ends_with(separators)
        // `components` leaves `.` out.
        && !text.split(separators).any(|name| name == "." || name == "..")
        && path.components().all(|component| match component {
            #[cfg(windows)]
            Component::Prefix(prefix) => {
                use std::path::Prefix;
                matches!(
                    prefix.kind(),
                    Prefix::Disk(_)
                        | Prefix::VerbatimDisk(_)
                        | Prefix::UNC(..)
                        | Prefix::VerbatimUNC(..)
                )
            }
            Component::Normal(name) => is_valid(&name.to_string_lossy()),
            _ => true,
        })
}

/// A file or folder that nobody can rename, delete or replace; Windows only. An empty folder
/// can still be turned into a link, so the removal checks `file` again and again.
struct Held {
    /// Taken from the open file itself.
    meta: Metadata,
    file: Option<File>,
}

/// Opens `path` itself, not what a link points to, for deletion. That fails if somebody has
/// it open and does not allow it, as a running backup mostly does.
fn hold(path: &Path) -> io::Result<Held> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        const FILE_READ_ATTRIBUTES: u32 = 0x80;
        const FILE_SHARE_READ: u32 = 0x1;
        const FILE_SHARE_WRITE: u32 = 0x2;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let mut options = fs::OpenOptions::new();
        options
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS);
        // An antivirus may read it for a moment.
        let file =
            crate::session::with_pauses(&[ErrorKind::PermissionDenied], || options.open(path))?;
        Ok(Held {
            meta: file.metadata()?,
            file: Some(file),
        })
    }
    #[cfg(not(windows))]
    {
        Ok(Held {
            meta: fs::symlink_metadata(path)?,
            file: None,
        })
    }
}

/// Fails if somebody has `path` open and does not allow to delete it.
fn check_not_in_use(path: &Path) -> io::Result<()> {
    match hold(path) {
        Err(e) if is_in_use(&e) => Err(e),
        // Whatever else is wrong shows when it is removed, if it is at all.
        _ => Ok(()),
    }
}

/// `ERROR_SHARING_VIOLATION`.
fn is_in_use(e: &io::Error) -> bool {
    cfg!(windows) && e.raw_os_error() == Some(32)
}

/// `path` with the end `old` of its name replaced by `new`; `None` if it ends otherwise.
fn with_suffix(path: &Path, old: &str, new: &str) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let split = name.len().checked_sub(old.len())?;
    let (base, end) = name.split_at_checked(split)?;
    if !end.eq_ignore_ascii_case(old) {
        return None;
    }
    let mut name = OsString::from(base);
    name.push(new);
    Some(path.with_file_name(name))
}

/// Removes `*.zip.partial` and its journal; the journal first, because without the archive
/// nothing would lead to it any more.
fn remove_zip(archive: &Path, held: Held) -> io::Result<()> {
    if let Some(encrypted) = with_suffix(archive, ".partial", ".age.partial") {
        check_not_in_use(&encrypted)?;
    }
    if let Some(journal) = with_suffix(archive, "", ".entries.jsonl") {
        match fs::symlink_metadata(&journal) {
            Ok(meta) if meta.is_file() => {
                check_not_in_use(&journal)?;
                remove_own(&journal, OwnKind::File)?;
            }
            // A folder or a link with this name is not ours.
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    drop(held);
    remove_own(archive, OwnKind::File)
}

/// Removes `*.zip.age.partial`. While a running backup checks it, it holds only the plain
/// archive.
fn remove_encrypted(encrypted: &Path, held: Held) -> io::Result<()> {
    if let Some(plain) = with_suffix(encrypted, ".age.partial", ".partial") {
        check_not_in_use(&plain)?;
    }
    drop(held);
    remove_own(encrypted, OwnKind::File)
}

/// Removes the folder with everything in it, [`MARKERS`] last.
fn remove_folder(folder: &Path, held: Held) -> io::Result<()> {
    // While a `dir` backup is written, its journal is open; the session holds its temporary
    // folder itself.
    check_not_in_use(&folder.join(JOURNAL))?;
    check_not_in_use(&folder.join(MANIFEST))?;
    remove_contents(folder, held.file.as_ref())?;
    // If another folder with content has taken the name since, it stays.
    remove_empty(folder, held.file)
}

#[cfg(test)]
#[path = "stale_tests.rs"]
mod tests;

#[cfg(all(test, windows))]
#[path = "stale_win_tests.rs"]
mod win_tests;
