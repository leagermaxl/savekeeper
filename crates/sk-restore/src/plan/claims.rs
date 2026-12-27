//! Which paths the files of a plan take, so that two of them never get the same one.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;

use super::decide::Content;

/// Longest file name of Windows, in UTF-16 units.
const MAX_NAME: usize = 255;

/// A path without regard to case, short enough to keep millions of them. It is a part of a
/// cryptographic hash, so a forged backup cannot make two paths look equal.
pub(crate) type Key = [u8; 16];

/// `real` is a path from [`Mapper::real`](crate::mapping::Mapper::real).
pub(crate) fn key(real: &Path) -> Key {
    let hash = blake3::hash(folded(&real.to_string_lossy()).as_bytes());
    let mut key = Key::default();
    key.copy_from_slice(&hash.as_bytes()[..size_of::<Key>()]);
    key
}

/// `text` without regard to case, character by character as NTFS does it:
/// [`str::to_lowercase`] gives a `Σ` at the end of a word another letter. No two names that
/// are one for NTFS stay different; a few that are two, as with the kelvin sign, become equal.
pub(crate) fn folded(text: &str) -> String {
    let fold = |c: char| {
        let mut lower = c.to_lowercase();
        match (lower.next(), lower.next()) {
            (Some(lower), None) => lower,
            _ => c,
        }
    };
    text.chars().map(fold).collect()
}

/// The paths of a plan.
#[derive(Default)]
pub(crate) struct Claims {
    /// Places of all files, whatever happens to them, and the names chosen for renamed ones.
    files: HashSet<Key>,
    /// Folders that files and empty folders need.
    folders: HashSet<Key>,
    /// Places that get a file or an empty folder, with the index of its entry.
    written: HashMap<Key, usize>,
    /// What is kept beside a place under another name.
    beside: HashSet<(Key, Content)>,
    /// The next number for a free name.
    numbers: HashMap<Key, u32>,
}

impl Claims {
    /// Notes the place of a file or an empty folder before anything is decided.
    pub fn add(&mut self, real: &Path, key: Key, is_dir: bool) {
        if is_dir {
            self.folders.insert(key);
        } else {
            self.files.insert(key);
        }
        for folder in real.ancestors().skip(1) {
            if !self.folders.insert(self::key(folder)) {
                break;
            }
        }
    }

    /// Whether another file of the plan needs a folder in this place.
    pub fn is_folder(&self, key: Key) -> bool {
        self.folders.contains(&key)
    }

    pub fn write(&mut self, key: Key, index: usize) {
        self.written.insert(key, index);
    }

    /// The entry that gets this place.
    pub fn writer(&self, key: Key) -> Option<usize> {
        self.written.get(&key).copied()
    }

    /// Whether an entry of the plan has this place, or a renamed file has this name.
    pub fn is_taken(&self, key: Key) -> bool {
        self.files.contains(&key) || self.folders.contains(&key)
    }

    pub fn take_name(&mut self, key: Key) {
        self.files.insert(key);
    }

    /// Whether this content is kept beside the place `key` already.
    pub fn is_beside(&self, key: Key, content: Content) -> bool {
        self.beside.contains(&(key, content))
    }

    pub fn put_beside(&mut self, key: Key, content: Content) {
        self.beside.insert((key, content));
    }

    /// Number for the next name to try instead of the path `key`, from 1.
    pub fn next_number(&mut self, key: Key) -> u32 {
        let number = self.numbers.entry(key).or_default();
        *number = number.saturating_add(1);
        *number
    }
}

/// `save (restored).dat`, `save (restored 2).dat`, … The name is not longer than NTFS allows.
pub(crate) fn restored_name(name: &OsStr, number: u32, is_dir: bool) -> String {
    let name = name.to_string_lossy();
    let (stem, extension) = match name.rfind('.') {
        // `.gitconfig` and a folder `v1.2` have no extension.
        Some(dot) if dot > 0 && !is_dir => name.split_at(dot),
        _ => (&*name, ""),
    };
    let suffix = match number {
        0 | 1 => " (restored)".to_owned(),
        number => format!(" (restored {number})"),
    };
    let length = |text: &str| text.encode_utf16().count();
    let (stem, extension) = if length(extension) + length(&suffix) < MAX_NAME {
        (stem, extension)
    } else {
        (&*name, "")
    };
    let mut left = MAX_NAME.saturating_sub(length(extension) + length(&suffix));
    let fits = |c: &char| match left.checked_sub(c.len_utf16()) {
        Some(rest) => {
            left = rest;
            true
        }
        None => false,
    };
    let stem: String = stem.chars().take_while(fits).collect();
    format!("{stem}{suffix}{extension}")
}
