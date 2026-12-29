//! Reading of the keys that are exported, by their exact paths (SPEC-06 §4.5): only `\`
//! separates keys, `/` is a part of a name.

use std::io;
use std::ops::Deref;

use sk_core::model::RegHive;
use sk_core::registry::{ExactKey, KeyState, RegData, RegistryReader};

/// `ERROR_KEY_DELETED`: the key was deleted while it was open.
const KEY_DELETED: i32 = 1018;

/// What one key has, in the order of the registry. `V` stands for a value.
pub(super) struct Listed<V> {
    pub values: Vec<V>,
    /// Names of the direct subkeys, UTF-16.
    pub subkeys: Vec<Vec<u16>>,
}

/// Reads one key at a time. Paths and names are UTF-16; `Ok(None)` means that there is no such
/// key, a key that cannot be read completely is an error.
pub(super) trait KeyReader: Send + Sync {
    /// Names of the values and subkeys.
    fn names(&self, hive: RegHive, path: &[u16]) -> io::Result<Option<Listed<Vec<u16>>>>;

    /// Values with their data, and names of the subkeys.
    fn content(&self, hive: RegHive, path: &[u16]) -> ReadContent;
}

/// Result of [`KeyReader::content`].
pub(super) type ReadContent = io::Result<Option<Listed<(Vec<u16>, RegData)>>>;

/// The registry of this computer.
pub(super) struct SystemKeys;

impl SystemKeys {
    fn read<V>(
        hive: RegHive,
        path: &[u16],
        values: impl FnOnce(&ExactKey) -> io::Result<Vec<V>>,
    ) -> io::Result<Option<Listed<V>>> {
        let Some(key) = ExactKey::open_to_list(hive, path)? else {
            return Ok(None);
        };
        let listed = values(&key).and_then(|values| {
            let subkeys = key.subkeys()?;
            Ok(Listed { values, subkeys })
        });
        match listed {
            Err(err) if err.raw_os_error() == Some(KEY_DELETED) => Ok(None),
            listed => listed.map(Some),
        }
    }
}

impl KeyReader for SystemKeys {
    fn names(&self, hive: RegHive, path: &[u16]) -> io::Result<Option<Listed<Vec<u16>>>> {
        Self::read(hive, path, ExactKey::value_names)
    }

    fn content(&self, hive: RegHive, path: &[u16]) -> ReadContent {
        Self::read(hive, path, ExactKey::values)
    }
}

/// Keys of a [`RegistryReader`], which also takes `/` for a separator: only for a single key and
/// in tests.
pub(super) struct ReaderKeys<R>(pub R);

impl<'r, R> KeyReader for ReaderKeys<R>
where
    R: Deref<Target = dyn RegistryReader + 'r> + Send + Sync,
{
    fn names(&self, hive: RegHive, path: &[u16]) -> io::Result<Option<Listed<Vec<u16>>>> {
        let content = self.content(hive, path)?;
        Ok(content.map(|content| Listed {
            values: content.values.into_iter().map(|(name, _)| name).collect(),
            subkeys: content.subkeys,
        }))
    }

    fn content(&self, hive: RegHive, path: &[u16]) -> ReadContent {
        let path = String::from_utf16_lossy(path);
        let Some(values) = self.0.values(hive, &path) else {
            return match self.0.key_state(hive, &path) {
                KeyState::Missing => Ok(None),
                KeyState::Present | KeyState::AccessDenied => Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "access denied",
                )),
            };
        };
        let units = |name: String| name.encode_utf16().collect();
        let values = values.into_iter().map(|v| (units(v.name), v.data));
        Ok(Some(Listed {
            values: values.collect(),
            subkeys: self.0.subkeys(hive, &path).into_iter().map(units).collect(),
        }))
    }
}
