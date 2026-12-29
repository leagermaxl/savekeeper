//! Reading without any loss, for the restore (SPEC-02 §3.4, SPEC-13 §4.4) and for exports
//! (SPEC-06 §4.5).

use std::io;

use super::RegData;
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

    /// Like [`open`](Self::open), also for [`subkeys`](Self::subkeys),
    /// [`value_names`](Self::value_names) and [`values`](Self::values). The path
    /// is UTF-16, as these lists give the names; one with a NUL is an error.
    pub fn open_to_list(hive: RegHive, path: &[u16]) -> io::Result<Option<Self>> {
        let root = crate::win::registry::hive_root(hive);
        let key = crate::win::registry::OpenKey::open_to_list(root, path)?;
        Ok(key.map(|key| Self { key }))
    }

    /// Names of the direct subkeys, in the order of the registry. An
    /// incomplete list is an error.
    pub fn subkeys(&self) -> io::Result<Vec<Vec<u16>>> {
        self.key.subkeys()
    }

    /// Names of the values, in the order of the registry, without reading the
    /// data. An incomplete list is an error.
    pub fn value_names(&self) -> io::Result<Vec<Vec<u16>>> {
        self.key.value_names()
    }

    /// All values, in the order of the registry. A text that [`RegData`] would
    /// change (a NUL inside, no NUL at the end, invalid UTF-16) is
    /// [`RegData::Other`] with its bytes. An incomplete list is an error.
    pub fn values(&self) -> io::Result<Vec<(Vec<u16>, RegData)>> {
        let values = self.key.values()?.into_iter();
        Ok(values
            .map(|(name, kind, bytes)| (name, super::value::decode_exact(kind, bytes)))
            .collect())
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

    /// Like [`open`](Self::open), also for the lists.
    pub fn open_to_list(_: RegHive, _: &[u16]) -> io::Result<Option<Self>> {
        Ok(None)
    }

    /// Names of the direct subkeys, in the order of the registry.
    pub fn subkeys(&self) -> io::Result<Vec<Vec<u16>>> {
        match self.none {}
    }

    /// Names of the values, in the order of the registry.
    pub fn value_names(&self) -> io::Result<Vec<Vec<u16>>> {
        match self.none {}
    }

    /// All values, in the order of the registry.
    pub fn values(&self) -> io::Result<Vec<(Vec<u16>, RegData)>> {
        match self.none {}
    }
}
