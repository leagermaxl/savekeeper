//! Reading without any loss, for the restore (SPEC-02 §3.4, SPEC-13 §4.4).

use std::io;

use crate::model::RegHive;

/// A key of this computer, open for reading its values.
///
/// Unlike [`RegistryReader`](super::RegistryReader) it takes paths and names
/// exactly: only `\` separates keys, `/` is a part of a name. It gives the
/// bytes as they are stored, and an error is never taken for a missing key or
/// value.
#[derive(Debug)]
pub struct ExactKey {
    #[cfg(windows)]
    key: crate::win::registry::OpenKey,
    #[cfg(not(windows))]
    none: std::convert::Infallible,
}

#[cfg(windows)]
impl ExactKey {
    /// Opens the key at `path` below `hive`. `None` only if there is no such
    /// key; always outside Windows.
    pub fn open(hive: RegHive, path: &str) -> io::Result<Option<Self>> {
        let root = crate::win::registry::hive_root(hive);
        let key = crate::win::registry::OpenKey::open(root, path)?;
        Ok(key.map(|key| Self { key }))
    }

    /// Type number and raw data of the value `name` (`""` is the default
    /// value). `None` only if there is no such value.
    pub fn value(&self, name: &str) -> io::Result<Option<(u32, Vec<u8>)>> {
        self.key.value(name)
    }
}

#[cfg(not(windows))]
impl ExactKey {
    /// Opens the key at `path` below `hive`. `None` only if there is no such
    /// key; always outside Windows.
    pub fn open(_: RegHive, _: &str) -> io::Result<Option<Self>> {
        Ok(None)
    }

    /// Type number and raw data of the value `name` (`""` is the default
    /// value). `None` only if there is no such value.
    pub fn value(&self, _: &str) -> io::Result<Option<(u32, Vec<u8>)>> {
        match self.none {}
    }
}
