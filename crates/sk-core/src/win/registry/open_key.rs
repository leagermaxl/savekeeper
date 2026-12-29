//! A key that is read exactly as it is stored, for `registry::ExactKey` (SPEC-02 §3.4).

use std::io;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND,
    ERROR_SUCCESS, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, HKEY,
    KEY_QUERY_VALUE, KEY_READ, REG_SAM_FLAGS, REG_VALUE_TYPE,
};

use super::{MAX_VALUE_NAME, VALUE_ATTEMPTS};
use crate::win::wide;

/// Key names are limited to 255 characters (plus the NUL).
const MAX_KEY_NAME: usize = 256;

/// First size of the buffer for value names. Windows copies through a buffer of the same size,
/// so with the largest one (`MAX_VALUE_NAME`) the lists take twice as long.
const USUAL_VALUE_NAME: usize = 256;

/// A value: name, type number and data.
pub(crate) type StoredValue = (Vec<u16>, u32, Vec<u8>);

/// An open key of a hive, closed on drop.
#[derive(Debug)]
pub(crate) struct OpenKey(HKEY);

impl OpenKey {
    /// Opens the key at exactly this path; `None` only if there is no such key. Only for
    /// [`value`](Self::value).
    pub fn open(root: HKEY, path: &str) -> io::Result<Option<Self>> {
        Self::open_with(root, &wide(path), KEY_QUERY_VALUE)
    }

    /// The same, also for the lists. The path is UTF-16 without a NUL.
    pub fn open_to_list(root: HKEY, path: &[u16]) -> io::Result<Option<Self>> {
        // The path would end there and lead to another key.
        if path.contains(&0) {
            let message = "a key name has a NUL character";
            return Err(io::Error::new(io::ErrorKind::InvalidInput, message));
        }
        let path: Vec<u16> = path.iter().copied().chain([0]).collect();
        Self::open_with(root, &path, KEY_READ)
    }

    /// `path` ends with a NUL.
    fn open_with(root: HKEY, path: &[u16], rights: REG_SAM_FLAGS) -> io::Result<Option<Self>> {
        debug_assert_eq!(path.last(), Some(&0));
        let mut handle = HKEY::default();
        // SAFETY: `path` is NUL-terminated and outlives the call; `handle`
        // receives the opened key.
        let status =
            unsafe { RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, rights, &mut handle) };
        match status {
            ERROR_SUCCESS => Ok(Some(Self(handle))),
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            error => Err(os_error(error)),
        }
    }

    /// Type and data of the value `name` as they are stored; `None` only if
    /// there is no such value.
    pub fn value(&self, name: &str) -> io::Result<Option<(u32, Vec<u8>)>> {
        self.query(&wide(name))
    }

    /// `name` ends with a NUL.
    fn query(&self, name: &[u16]) -> io::Result<Option<(u32, Vec<u8>)>> {
        debug_assert_eq!(name.last(), Some(&0));
        // Never larger than the value: into the rest of a buffer Windows writes the end of a
        // text, and that changes the last byte of an odd number of bytes.
        let mut data = Vec::new();
        for _ in 0..VALUE_ATTEMPTS {
            let mut kind = REG_VALUE_TYPE::default();
            let mut size = u32::try_from(data.len()).unwrap_or(u32::MAX);
            // SAFETY: the key is open, `name` is NUL-terminated and `data`
            // holds at least `size` bytes, as passed.
            let status = unsafe {
                RegQueryValueExW(
                    self.0,
                    PCWSTR(name.as_ptr()),
                    None,
                    Some(&mut kind),
                    Some(data.as_mut_ptr()),
                    Some(&mut size),
                )
            };
            match status {
                ERROR_SUCCESS if size as usize == data.len() => {
                    return Ok(Some((kind.0, data)));
                }
                ERROR_FILE_NOT_FOUND => return Ok(None),
                // It may also have changed between two calls.
                ERROR_SUCCESS | ERROR_MORE_DATA => data = vec![0u8; size as usize],
                error => return Err(os_error(error)),
            }
        }
        Err(os_error(ERROR_MORE_DATA))
    }

    /// Names of the direct subkeys, in the order of the registry.
    pub fn subkeys(&self) -> io::Result<Vec<Vec<u16>>> {
        let mut names = Vec::new();
        let mut name = [0u16; MAX_KEY_NAME];
        for index in 0.. {
            let mut len = name.len() as u32;
            // SAFETY: the key is open; `name` holds `len` characters.
            let status = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            match status {
                ERROR_SUCCESS => names.push(name[..len as usize].to_vec()),
                ERROR_NO_MORE_ITEMS => break,
                error => return Err(os_error(error)),
            }
        }
        Ok(names)
    }

    /// Names of the values, in the order of the registry. The data is not read.
    pub fn value_names(&self) -> io::Result<Vec<Vec<u16>>> {
        let mut names = Vec::new();
        let mut name = vec![0u16; USUAL_VALUE_NAME];
        for index in 0.. {
            match self.enum_value(index, &mut name, None)? {
                Some((len, ..)) => names.push(name[..len].to_vec()),
                None => break,
            }
        }
        Ok(names)
    }

    /// All values as they are stored, in the order of the registry.
    pub fn values(&self) -> io::Result<Vec<StoredValue>> {
        let mut values = Vec::new();
        let mut name = vec![0u16; USUAL_VALUE_NAME];
        let mut data = vec![0u8; 4096];
        for index in 0.. {
            match self.enum_value(index, &mut name, Some(&mut data))? {
                Some((len, kind, size)) => {
                    let name = &name[..len];
                    let stored = if size % 2 == 0 || name.contains(&0) {
                        None
                    } else {
                        // The large buffer may have changed the last byte, see `query`.
                        let name: Vec<u16> = name.iter().copied().chain([0]).collect();
                        self.query(&name)?
                    };
                    let (kind, data) = stored.unwrap_or_else(|| (kind, data[..size].to_vec()));
                    values.push((name.to_vec(), kind, data));
                }
                None => break,
            }
        }
        Ok(values)
    }

    /// Reads the value at `index` into the buffers: length of the name, type, size of the data.
    /// Both grow if the value needs it. `None` after the last value.
    fn enum_value(
        &self,
        index: u32,
        name: &mut Vec<u16>,
        mut data: Option<&mut Vec<u8>>,
    ) -> io::Result<Option<(usize, u32, usize)>> {
        for _ in 0..=VALUE_ATTEMPTS {
            let mut name_len = u32::try_from(name.len()).unwrap_or(u32::MAX);
            let mut kind = 0u32;
            let mut size = data
                .as_ref()
                .map_or(0, |data| u32::try_from(data.len()).unwrap_or(u32::MAX));
            // SAFETY: the key is open; `name` holds `name_len` characters and `data`, if it is
            // asked for, `size` bytes, as passed.
            let status = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut name_len,
                    None,
                    Some(&mut kind),
                    data.as_mut().map(|data| data.as_mut_ptr()),
                    data.is_some().then_some(&raw mut size),
                )
            };
            match (status, &mut data) {
                (ERROR_SUCCESS, _) => {
                    return Ok(Some((name_len as usize, kind, size as usize)));
                }
                (ERROR_NO_MORE_ITEMS, _) => return Ok(None),
                // The name is too long, or else the data.
                (ERROR_MORE_DATA, _) if name.len() < MAX_VALUE_NAME => {
                    name.resize(MAX_VALUE_NAME, 0);
                }
                // It may also grow between two calls.
                (ERROR_MORE_DATA, Some(data)) => {
                    let len = data.len().saturating_mul(2).max(size as usize);
                    data.resize(len, 0);
                }
                (error, _) => return Err(os_error(error)),
            }
        }
        Err(os_error(ERROR_MORE_DATA))
    }
}

impl Drop for OpenKey {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `open_with` and is not used afterwards.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn os_error(error: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(error.0 as i32)
}
