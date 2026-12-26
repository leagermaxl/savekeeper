//! Looks for backups on one drive.

use std::fs::{self, DirEntry, File};
use std::io::{self, BufReader};
use std::path::Path;
use std::sync::Arc;

use sk_core::fs::{cloud_state, CloudState};
use sk_core::path::to_extended;
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use super::summary::{self, is_plausible};
use super::watch::{Watch, Watched};
use super::FoundBackup;
use crate::container::{starts_with, Container, OpenError, ReadError, AGE_MAGIC};
use crate::manifest::MANIFEST;
use crate::zip_end::Limits;

/// Start of the default name of a backup (SPEC-10 FR-10-14), in lower case.
const PREFIX: &str = "savekeeper-";
/// Folders of Windows and of programs, on any drive: an older Windows may be on another one.
const SYSTEM_FOLDERS: [&str; 4] = [
    "windows",
    "program files",
    "program files (x86)",
    "program files (arm)",
];
/// The largest archive to look into: its list of files is read into memory. About 300,000
/// files need that many bytes.
const LIMITS: Limits = Limits {
    files: 500_000,
    bytes: 64 << 20,
};
/// How much of an archive is read, in bytes: the list and a little more.
const MAX_ARCHIVE_READ: u64 = LIMITS.bytes + (16 << 20);

/// Gives the backups in `root` and in its folders to `found`. What cannot be read is
/// skipped; links are not followed. The error says that the search was given up.
pub(super) fn drive(
    root: &Path,
    watch: &Arc<Watch>,
    found: &mut dyn FnMut(FoundBackup),
) -> io::Result<()> {
    // The files of a `dir` backup may lie in the root itself.
    if let Some(backup) = folder(root, watch)? {
        found(backup);
    }
    for entry in entries(root) {
        watch.answered()?;
        let name = lower_name(&entry);
        match kind(&entry) {
            Some(Kind::File) => archive(&root.join(entry.file_name()), &entry, watch, found)?,
            Some(Kind::Folder)
                if !is_partial(&name) && !SYSTEM_FOLDERS.contains(&name.as_str()) =>
            {
                let path = root.join(entry.file_name());
                match folder(&path, watch)? {
                    Some(backup) => found(backup),
                    None => first_level(&path, watch, found)?,
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Looks into a folder of the root. A folder in it must have a name like that of a backup:
/// there may be thousands.
fn first_level(
    parent: &Path,
    watch: &Arc<Watch>,
    found: &mut dyn FnMut(FoundBackup),
) -> io::Result<()> {
    for entry in entries(parent) {
        watch.answered()?;
        let name = lower_name(&entry);
        let path = parent.join(entry.file_name());
        match kind(&entry) {
            Some(Kind::File) => archive(&path, &entry, watch, found)?,
            Some(Kind::Folder) if name.starts_with(PREFIX) && !is_partial(&name) => {
                if let Some(backup) = folder(&path, watch)? {
                    found(backup);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Entries of a folder up to the first error: a removed drive could give it again and again.
fn entries(folder: &Path) -> impl Iterator<Item = DirEntry> {
    let entries = fs::read_dir(to_extended(folder)).ok();
    entries.into_iter().flatten().map_while(Result::ok)
}

enum Kind {
    File,
    Folder,
}

/// `None` for links and everything unusual.
fn kind(entry: &DirEntry) -> Option<Kind> {
    let kind = entry.file_type().ok()?;
    if kind.is_file() {
        Some(Kind::File)
    } else {
        kind.is_dir().then_some(Kind::Folder)
    }
}

fn lower_name(entry: &DirEntry) -> String {
    entry.file_name().to_string_lossy().to_lowercase()
}

/// Whether this is the name of an unfinished backup.
fn is_partial(name: &str) -> bool {
    name.ends_with(".partial")
}

/// Gives the file at `path` to `found` if it is a backup.
fn archive(
    path: &Path,
    entry: &DirEntry,
    watch: &Arc<Watch>,
    found: &mut dyn FnMut(FoundBackup),
) -> io::Result<()> {
    let name = lower_name(entry);
    let has_name = name.ends_with(".zip.age") || name.starts_with(PREFIX) && name.ends_with(".zip");
    if !has_name {
        return Ok(());
    }
    let backup = entry
        .metadata()
        .ok()
        .and_then(|meta| read_archive(path, &name, meta.len(), watch));
    // If the search was given up, that is why it could not be read.
    watch.answered()?;
    backup.into_iter().for_each(found);
    Ok(())
}

/// What an archive is shows its content. One that is damaged or too large to look into is
/// in the list too, without details: the user should know that it is there.
fn read_archive(path: &Path, name: &str, size: u64, watch: &Arc<Watch>) -> Option<FoundBackup> {
    let without_details = |encrypted| FoundBackup {
        path: path.to_path_buf(),
        size,
        encrypted,
        finished_at: date_in(name),
        machine: None,
        status: None,
    };
    let path = to_extended(path);
    if cloud_state(&path).ok()? == CloudState::CloudOnly {
        return Some(without_details(name.ends_with(".age")));
    }
    let mut file = Watched::new(File::open(&path).ok()?, watch, MAX_ARCHIVE_READ);
    if starts_with(&mut file, AGE_MAGIC).ok()? {
        return Some(without_details(true));
    }
    let container = match Container::open_zip(Box::new(BufReader::new(file)), LIMITS) {
        Ok(container) => container,
        Err(OpenError::Read(ReadError::Damaged(_))) => return Some(without_details(false)),
        Err(_) => return None,
    };
    let summary = container
        .read(MANIFEST, |manifest| summary::read(manifest, watch))
        .and_then(|summary| Ok(summary?));
    match summary {
        Ok(summary) => summary.map(|summary| FoundBackup {
            finished_at: summary.finished_at.or_else(|| date_in(name)),
            machine: summary.machine,
            status: summary.status,
            ..without_details(false)
        }),
        Err(ReadError::Damaged(_)) => Some(without_details(false)),
        Err(_) => None,
    }
}

/// The `dir` backup in the folder at `path`, if it is one. Its manifest tells that, so
/// without a readable one there is nothing to show.
fn folder(path: &Path, watch: &Arc<Watch>) -> io::Result<Option<FoundBackup>> {
    let folder = to_extended(path);
    let manifest = folder.join(MANIFEST);
    let state = cloud_state(&manifest);
    watch.answered()?;
    if !matches!(state, Ok(CloudState::Local)) {
        return Ok(None);
    }
    let summary = Container::Dir(folder).read(MANIFEST, |file| summary::read(file, watch));
    let backup = summary.ok().and_then(Result::ok).flatten().map(|summary| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        FoundBackup {
            path: path.to_path_buf(),
            size: summary::archive_bytes(&manifest, watch).unwrap_or(0),
            encrypted: false,
            finished_at: summary.finished_at.or_else(|| date_in(&name)),
            machine: summary.machine,
            status: summary.status,
        }
    });
    watch.answered()?;
    Ok(backup)
}

/// The last `YYYYMMDD-HHMM` in the name of a backup (SPEC-10 FR-10-14). It is the local time
/// of the computer that made it; the time zone of this one is the best guess.
pub(super) fn date_in(name: &str) -> Option<OffsetDateTime> {
    const LENGTH: usize = 13;
    let name = name.as_bytes();
    let is_digit = |at: Option<&u8>| at.is_some_and(u8::is_ascii_digit);
    let date = (0..=name.len().checked_sub(LENGTH)?).rev().find_map(|at| {
        let is_part = is_digit(at.checked_sub(1).and_then(|before| name.get(before)))
            || is_digit(name.get(at + LENGTH));
        (!is_part).then(|| parse_date(&name[at..at + LENGTH]))?
    })?;
    let offset_at = |date| UtcOffset::local_offset_at(date).unwrap_or(UtcOffset::UTC);
    let near = offset_at(date.assume_utc());
    Some(date.assume_offset(offset_at(date.assume_offset(near))))
}

fn parse_date(text: &[u8]) -> Option<PrimitiveDateTime> {
    let (date, time) = std::str::from_utf8(text).ok()?.split_once('-')?;
    let digits = |text: &str| text.bytes().all(|b| b.is_ascii_digit());
    if date.len() != 8 || !digits(date) || !digits(time) {
        return None;
    }
    let year = date[..4].parse().ok().filter(|year| is_plausible(*year))?;
    let month = Month::try_from(date[4..6].parse::<u8>().ok()?).ok()?;
    let day = Date::from_calendar_date(year, month, date[6..].parse().ok()?).ok()?;
    let time = Time::from_hms(time[..2].parse().ok()?, time[2..].parse().ok()?, 0).ok()?;
    Some(PrimitiveDateTime::new(day, time))
}
