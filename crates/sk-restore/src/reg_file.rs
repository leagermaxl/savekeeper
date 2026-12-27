//! Reads the `.reg` files of a backup (SPEC-13 §4.4). They are untrusted, and `reg.exe` would
//! write whatever they say.
//!
//! Only what `reg.exe export` and the serializer of sk-system write is accepted; everything
//! else, also what `reg.exe` or regedit would take, makes the file unusable. The file itself
//! never gets to `reg.exe`: [`RegFile::to_bytes`] makes a new one from what was understood, with
//! all data as hexadecimal numbers. So a difference between this reader and the one of `reg.exe`
//! cannot lead to a key that was not checked. It also saves values that `reg.exe` exports but
//! cannot import: strings with line breaks.

mod parse;
mod places;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use sk_core::model::RegHive;
use sk_core::registry::{ExactKey, RegData, RegValue};

pub(crate) use places::{check_key, starts_programs};

use crate::plan::BlockReason;

const REG_SZ: u32 = 1;
const REG_LINK: u32 = 6;

/// Keys of `HKEY_CURRENT_USER` with their values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RegFile {
    /// By the folded path.
    keys: BTreeMap<String, Key>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    /// Path below the hive.
    path: String,
    /// By the folded name.
    values: BTreeMap<String, Value>,
}

/// A value with its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Value {
    /// `""` is the default value.
    pub name: String,
    kind: u32,
    data: Vec<u8>,
}

/// The keys that a file may have.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Scope<'a> {
    /// The key of the finding, normalized.
    pub key: &'a str,
    /// Also the keys below it.
    pub recursive: bool,
}

/// Why a file is not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unusable {
    /// It writes to a place where nothing may be written.
    Blocked(BlockReason),
    /// It is not a file that a backup has.
    Invalid(&'static str),
}

impl Value {
    /// Whether both have the same type and data. The NUL at the end of a text does not count: a
    /// program may leave it out, and an export does not tell.
    fn is_same(&self, other: &Self) -> bool {
        self.kind == other.kind
            && match self.kind {
                REG_SZ => text(&self.data) == text(&other.data),
                _ => self.data == other.data,
            }
    }
}

fn text(mut data: &[u8]) -> &[u8] {
    while let (0, Some(rest)) = (data.len() % 2, data.strip_suffix(&[0, 0])) {
        data = rest;
    }
    data
}

impl RegFile {
    /// Reads a file that may have only keys of `scope`.
    pub fn parse(bytes: &[u8], scope: Scope<'_>) -> Result<Self, Unusable> {
        parse::parse(bytes, scope)
    }

    /// Whether it makes a link of a key, or something that looks like one. No backup of a
    /// program has that: `reg.exe` exports the keys that a link leads to.
    pub fn has_links(&self) -> bool {
        let mut values = self.keys.values().flat_map(|key| key.values.values());
        values.any(|value| value.kind == REG_LINK)
    }

    /// A file for `reg.exe import` that only sets values. `None` if a name has a line break:
    /// there is no way to write it.
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        let keys = self.keys.values().map(|key| {
            let values = key.values.values().map(|value| RegValue {
                name: value.name.clone(),
                data: RegData::Other {
                    kind: value.kind,
                    bytes: value.data.clone(),
                },
            });
            (key.path.clone(), values.collect())
        });
        let keys: Vec<_> = keys.collect();
        sk_system::reg_keys_file(RegHive::Hkcu, &keys)
    }

    /// Paths of all keys.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.keys.values().map(|key| key.path.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    fn value(&self, key: &str, name: &str) -> Option<&Value> {
        self.keys.get(key)?.values.get(name)
    }

    /// The same keys and values as they are in the registry now; what is not there is left out.
    /// `reg.exe export` is not used for this: with long names it leaves values and keys out and
    /// reports a success.
    pub fn read_now(&self) -> io::Result<Self> {
        let mut now = Self::default();
        for (id, key) in &self.keys {
            let Some(open) = ExactKey::open(RegHive::Hkcu, &key.path)? else {
                continue;
            };
            let mut values = BTreeMap::new();
            for (id, value) in &key.values {
                if let Some((kind, data)) = open.value(&value.name)? {
                    let name = value.name.clone();
                    values.insert(id.clone(), Value { name, kind, data });
                }
            }
            let path = key.path.clone();
            now.keys.insert(id.clone(), Key { path, values });
        }
        Ok(now)
    }

    /// Whether an import of `other` would change nothing.
    pub fn contains(&self, other: &Self) -> bool {
        other.keys.iter().all(|(path, key)| {
            self.keys.contains_key(path)
                && key.values.iter().all(|(name, value)| {
                    self.value(path, name).is_some_and(|own| own.is_same(value))
                })
        })
    }

    /// Whether an import adds keys or values to those of `old`.
    pub fn adds_to(&self, old: &Self) -> bool {
        self.keys.iter().any(|(path, key)| {
            old.keys
                .get(path)
                .is_none_or(|old| key.values.keys().any(|name| !old.values.contains_key(name)))
        })
    }

    fn add(&mut self, path: String) -> Option<&mut Key> {
        let values = BTreeMap::new();
        match self.keys.entry(fold(&path)) {
            std::collections::btree_map::Entry::Occupied(_) => None,
            std::collections::btree_map::Entry::Vacant(place) => {
                Some(place.insert(Key { path, values }))
            }
        }
    }
}

/// What a rollback has to do.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Undo {
    /// Old values to set again.
    pub import: RegFile,
    /// Keys with values that were changed after the restore: these stay.
    pub changed: BTreeSet<String>,
}

/// Compares what a restore has set (`restored`) with what was there before (`old`) and what is
/// there `now`. An old value returns if the restored one is still there, or is gone; one that
/// was changed since stays (FR-13-19). It does not matter how far the restore got.
pub(crate) fn undo(restored: &RegFile, old: &RegFile, now: &RegFile) -> Undo {
    let mut undo = Undo::default();
    for (path, key) in &restored.keys {
        for (name, value) in &key.values {
            let old = old.value(path, name);
            let now = now.value(path, name);
            let is_restored = now.is_none_or(|now| now.is_same(value));
            match (old, now) {
                (Some(old), Some(now)) if old.is_same(now) => {}
                (Some(old), _) if is_restored => {
                    let path = key.path.clone();
                    let place = undo.import.keys.entry(fold(&path));
                    let values = BTreeMap::new();
                    let place = place.or_insert(Key { path, values });
                    place.values.insert(name.clone(), old.clone());
                }
                _ if is_restored => {}
                _ => {
                    undo.changed.insert(key.path.clone());
                }
            }
        }
    }
    undo
}

/// A name for comparisons: the registry does not tell `a` from `A`. Character by character, like
/// Windows: `ß` is not `SS`.
fn fold(name: &str) -> String {
    name.chars().map(fold_char).collect()
}

/// Two characters are one if either is the only counterpart of the other: `ı` is not `i`,
/// because `I` leads to `i`. Windows does the same with an older table, so it may tell apart
/// some that are one here, but not the other way round: a test compares them.
fn fold_char(c: char) -> char {
    let (upper, lower) = (single(c.to_uppercase()), single(c.to_lowercase()));
    match (upper, lower) {
        (Some(upper), _) if upper != c && single(upper.to_lowercase()) == Some(c) => upper,
        // Titlecase letters such as `ᾈ`, the counterpart of `ᾀ`; `ᾀ` in capitals is `ἈΙ`.
        (_, Some(lower)) if lower != c && single(lower.to_uppercase()).is_none() => lower,
        _ => c,
    }
}

fn single(mut chars: impl Iterator<Item = char>) -> Option<char> {
    chars.next().filter(|_| chars.next().is_none())
}
