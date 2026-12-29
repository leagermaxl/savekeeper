//! Is everything in the `.reg` file that `reg.exe` has written? (SPEC-06 §4.5, T-06-18)
//!
//! `reg.exe export` ends with code 0 although it has left out values with names of 256
//! characters or more, keys with names of 255 characters, and everything after them. So the
//! names in the file are compared with those in the registry. The data is not compared.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;

use sk_core::model::RegHive;
use sk_core::CancellationToken;

use super::keys::KeyReader;
use super::names::{has_end, Name, Names};
use super::reg_file::{hive_path, is_writable};
use crate::error::ExportError;

const SEPARATOR: u16 = b'\\' as u16;

/// Compares `file` with `hive\key`, which is normalized: the number of values and subkeys that
/// the registry has and the file does not. A subkey counts once with everything below it.
///
/// A file without its end ([`has_end`]) counts as one loss more: its last value is damaged.
/// Every name that no line of a `.reg` file can hold ([`is_writable`]) counts as lost, and so
/// does a key that cannot be read. A key that is gone meanwhile does not.
pub(super) fn lost(
    keys: &dyn KeyReader,
    hive: RegHive,
    key: &str,
    file: &Path,
    cancel: &CancellationToken,
) -> Result<usize, ExportError> {
    let root: Vec<u16> = key.encode_utf16().collect();
    let mut file = File::open(file)?;
    let mut check = Check {
        keys,
        hive,
        expected: HashMap::from([(fold(&root), root)]),
        lost: usize::from(!has_end(&mut file)?),
    };
    let hive_name: Vec<u16> = hive_path(hive, "").encode_utf16().collect();
    let mut names = Names::new(file, cancel);
    // The key whose values come now.
    let mut open: Option<(Vec<u16>, HashSet<Vec<u16>>)> = None;
    while let Some(name) = names.next()? {
        match name {
            Name::Value(name) => {
                if let Some((_, values)) = &mut open {
                    values.insert(fold(&name));
                }
            }
            Name::Key(path) => {
                if let Some((path, values)) = open.take() {
                    check.key(&path, &values);
                }
                if cancel.is_cancelled() {
                    return Err(ExportError::Cancelled);
                }
                open = match path.strip_prefix(&hive_name[..]) {
                    Some([]) => Some(Vec::new()),
                    Some([SEPARATOR, path @ ..]) => Some(path.to_vec()),
                    _ => None,
                }
                .map(|path| (path, HashSet::new()));
            }
        }
    }
    if let Some((path, values)) = open {
        check.key(&path, &values);
    }
    check.finish(cancel)
}

struct Check<'a> {
    keys: &'a dyn KeyReader,
    hive: RegHive,
    /// Keys that the file must still have, by the folded path. `reg.exe` writes a key before
    /// its subkeys, so there are never many.
    expected: HashMap<Vec<u16>, Vec<u16>>,
    lost: usize,
}

impl Check<'_> {
    /// Compares the key at `path`, which has the folded `values` in the file.
    fn key(&mut self, path: &[u16], values: &HashSet<Vec<u16>>) {
        let id = fold(path);
        // Not a key of this branch, or deleted before its parent was read here.
        if self.expected.remove(&id).is_none() {
            return;
        }
        let listed = match self.keys.names(self.hive, path) {
            Ok(Some(listed)) => listed,
            Ok(None) => return,
            Err(_) => {
                self.lost += 1;
                return;
            }
        };
        for name in listed.values {
            if !is_writable(&name) || !values.contains(&fold(&name)) {
                self.lost += 1;
            }
        }
        for name in listed.subkeys {
            if is_writable(&name) {
                let child = join(&id, &fold(&name));
                self.expected.insert(child, join(path, &name));
            } else {
                self.lost += 1;
            }
        }
    }

    fn finish(mut self, cancel: &CancellationToken) -> Result<usize, ExportError> {
        for path in self.expected.into_values() {
            if cancel.is_cancelled() {
                return Err(ExportError::Cancelled);
            }
            if !matches!(self.keys.names(self.hive, &path), Ok(None)) {
                self.lost += 1;
            }
        }
        Ok(self.lost)
    }
}

fn join(path: &[u16], name: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(path.len() + 1 + name.len());
    out.extend_from_slice(path);
    if !path.is_empty() {
        out.push(SEPARATOR);
    }
    out.extend_from_slice(name);
    out
}

/// A name for comparisons: the registry does not tell `a` from `A`. Unit by unit, like Windows:
/// `ß` is not `SS`, and characters outside of the BMP have no case.
fn fold(name: &[u16]) -> Vec<u16> {
    name.iter().map(|unit| fold_unit(*unit)).collect()
}

/// Two characters are one if one is the only capital letter of the other and leads back to it:
/// `ı` is not `i`, although both have the capital letter `I`.
fn fold_unit(unit: u16) -> u16 {
    if let Ok(ascii) = u8::try_from(unit) {
        if ascii.is_ascii() {
            return ascii.to_ascii_uppercase().into();
        }
    }
    let upper = char::from_u32(unit.into()).and_then(|c| {
        let upper = single(c.to_uppercase())?;
        (single(upper.to_lowercase()) == Some(c)).then_some(upper)
    });
    upper
        .and_then(|upper| u16::try_from(u32::from(upper)).ok())
        .unwrap_or(unit)
}

fn single(mut chars: impl Iterator<Item = char>) -> Option<char> {
    chars.next().filter(|_| chars.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_folded_unit_by_unit() {
        let fold = |text: &str| fold(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(fold(r"Ключ É\a/z"), fold(r"КЛЮЧ é\A/Z"));
        for (one, other) in [("ı", "i"), ("ß", "ss"), ("ſ", "s"), ("a/b", r"a\b")] {
            assert_ne!(fold(one), fold(other), "{one}");
        }
        // Not a character on its own.
        assert_eq!(super::fold(&[0xD800, 0x61]), [0xD800, 0x41]);
    }
}
