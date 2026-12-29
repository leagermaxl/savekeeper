//! Own `.reg` serializer: the fallback of [`export_registry`] when `reg.exe` cannot be used
//! (SPEC-06 §4.5, §5, T-06-10).
//!
//! The branch is read through [`KeyReader`] by exact paths, so it is only read (principle P1)
//! and testable on `MemRegistry`. The output is the format `reg export` and regedit write and `reg import` reads:
//! UTF-16LE with BOM, CRLF line ends, the header `Windows Registry Editor Version 5.00`,
//! one `[HKEY_…\key]` section per key (depth first, the key before its subkeys, in the
//! order of the reader), the values of the key below it and an empty line after each
//! section. Long `hex` lines are wrapped like regedit does (`,\` and two spaces).
//!
//! [`export_registry`]: crate::export_registry

#[cfg(test)]
mod tests;
#[cfg(test)]
#[cfg(windows)]
mod win_tests;

use std::fmt::Write as _;

use sk_core::model::RegHive;
use sk_core::registry::{normalize_key, RegData, RegValue, RegistryReader};
use sk_core::CancellationToken;

use super::keys::{KeyReader, ReaderKeys};
use crate::error::ExportError;

/// First line of every `.reg` file of this format.
pub(crate) const REG_FILE_HEADER: &str = "Windows Registry Editor Version 5.00";

/// Line end of `.reg` files.
const CRLF: &str = "\r\n";

/// Line length at which regedit wraps `hex` data: a line is broken after the comma
/// that brings its length (in UTF-16 units) to this value or beyond.
const MAX_HEX_CHARS: usize = 77;

/// Registry value type numbers used in `hex(N):` (`winnt.h`).
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_BINARY: u32 = 3;
const REG_MULTI_SZ: u32 = 7;
const REG_QWORD: u32 = 11;

/// What [`serialize_branch`] has made.
#[derive(Debug)]
pub(super) struct Serialized {
    /// The `.reg` text.
    pub text: String,
    /// Values and subkeys that are not in it; a subkey counts once with everything below it.
    pub left_out: usize,
}

/// The `.reg` text of `hive\key` with all its values and subkeys.
///
/// The root key must be readable: a missing one gives [`ExportError::NotAvailable`], any
/// other failure [`ExportError::Io`]. A subkey that cannot be read is left out with its
/// subtree, as is a key or value whose name a `.reg` line cannot hold ([`is_writable`]);
/// both are logged and counted. A subkey removed meanwhile is not. The token is checked
/// before every key: [`ExportError::Cancelled`].
pub(super) fn serialize_branch(
    keys: &dyn KeyReader,
    hive: RegHive,
    key: &str,
    cancel: &CancellationToken,
) -> Result<Serialized, ExportError> {
    serialize(keys, hive, key, true, cancel)
}

/// The `.reg` text of `hive\key` alone: its values, without subkeys. Otherwise the same
/// as [`serialize_branch`].
pub(crate) fn serialize_values(
    registry: &dyn RegistryReader,
    hive: RegHive,
    key: &str,
) -> Result<String, ExportError> {
    let cancel = CancellationToken::new();
    serialize(&ReaderKeys(registry), hive, key, false, &cancel).map(|made| made.text)
}

/// The `.reg` text of `keys` with their values; `None` if a name has a line break.
pub(crate) fn serialize_keys(hive: RegHive, keys: &[(String, Vec<RegValue>)]) -> Option<String> {
    let mut out = format!("{REG_FILE_HEADER}{CRLF}");
    for (key, values) in keys {
        if has_line_break(key) || values.iter().any(|value| has_line_break(&value.name)) {
            return None;
        }
        let _ = write!(out, "{CRLF}[{}]{CRLF}", hive_path(hive, key));
        for value in values {
            write_value(&mut out, value);
            out.push_str(CRLF);
        }
    }
    out.push_str(CRLF);
    Some(out)
}

fn serialize(
    keys: &dyn KeyReader,
    hive: RegHive,
    key: &str,
    recursive: bool,
    cancel: &CancellationToken,
) -> Result<Serialized, ExportError> {
    let mut out = format!("{REG_FILE_HEADER}{CRLF}");
    let mut stack = vec![normalize_key(key)];
    let mut is_root = true;
    let mut left_out = 0;
    while let Some(path) = stack.pop() {
        if cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        let units: Vec<u16> = path.encode_utf16().collect();
        let content = match keys.content(hive, &units) {
            Ok(Some(content)) => content,
            Ok(None) if is_root => return Err(ExportError::NotAvailable),
            Err(err) if is_root => return Err(err.into()),
            // Removed meanwhile.
            Ok(None) => continue,
            Err(err) => {
                tracing::warn!(key = %hive_path(hive, &path), error = %err, "registry key skipped: cannot be read");
                left_out += 1;
                continue;
            }
        };
        is_root = false;

        let _ = write!(out, "{CRLF}[{}]{CRLF}", hive_path(hive, &path));
        for (name, data) in content.values {
            let Some(name) = writable(&name) else {
                tracing::warn!(key = %hive_path(hive, &path), "registry value skipped: its name cannot be written");
                left_out += 1;
                continue;
            };
            write_value(&mut out, &RegValue { name, data });
            out.push_str(CRLF);
        }

        if !recursive {
            break;
        }
        for name in content.subkeys.iter().rev() {
            let Some(name) = writable(name) else {
                tracing::warn!(key = %hive_path(hive, &path), "registry subkey skipped: its name cannot be written");
                left_out += 1;
                continue;
            };
            stack.push(if path.is_empty() {
                name
            } else {
                format!("{path}\\{name}")
            });
        }
    }
    out.push_str(CRLF);
    Ok(Serialized {
        text: out,
        left_out,
    })
}

/// Whether a line of a `.reg` file can hold the name of a key or value: it is valid UTF-16
/// without line breaks and NUL characters.
pub(super) fn is_writable(name: &[u16]) -> bool {
    writable(name).is_some()
}

fn writable(name: &[u16]) -> Option<String> {
    let name = String::from_utf16(name).ok()?;
    (!has_line_break(&name) && !name.contains('\0')).then_some(name)
}

/// The bytes of a `.reg` file with `text`: UTF-16LE with BOM.
pub(crate) fn encode_reg_file(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    bytes
}

/// `HKEY_CURRENT_USER\<key>` / `HKEY_LOCAL_MACHINE\<key>`, the section name in `.reg`.
pub(super) fn hive_path(hive: RegHive, key: &str) -> String {
    let root = match hive {
        RegHive::Hkcu => "HKEY_CURRENT_USER",
        RegHive::Hklm => "HKEY_LOCAL_MACHINE",
    };
    if key.is_empty() {
        root.to_owned()
    } else {
        format!("{root}\\{key}")
    }
}

fn has_line_break(s: &str) -> bool {
    s.contains(['\r', '\n'])
}

/// One value line (without the line end): `"name"=<data>`, `@=<data>` for the default value.
fn write_value(out: &mut String, value: &RegValue) {
    let prefix = if value.name.is_empty() {
        "@=".to_owned()
    } else {
        format!("\"{}\"=", escape(&value.name))
    };
    out.push_str(&prefix);
    let prefix_len = utf16_len(&prefix);
    match &value.data {
        RegData::String(s) if !has_line_break(s) => {
            let _ = write!(out, "\"{}\"", escape(s));
        }
        // A line break cannot stand inside a quoted string: written as raw REG_SZ.
        RegData::String(s) => write_hex(out, prefix_len, REG_SZ, &utf16z(&[s])),
        RegData::ExpandString(s) => write_hex(out, prefix_len, REG_EXPAND_SZ, &utf16z(&[s])),
        RegData::MultiString(items) => {
            let mut bytes = utf16z(items);
            bytes.extend_from_slice(&[0, 0]);
            write_hex(out, prefix_len, REG_MULTI_SZ, &bytes);
        }
        RegData::Dword(v) => {
            let _ = write!(out, "dword:{v:08x}");
        }
        RegData::Qword(v) => write_hex(out, prefix_len, REG_QWORD, &v.to_le_bytes()),
        RegData::Binary(bytes) => write_hex(out, prefix_len, REG_BINARY, bytes),
        RegData::Other { kind, bytes } => write_hex(out, prefix_len, *kind, bytes),
    }
}

/// `\` and `"` escaped with a backslash, as in a quoted `.reg` string.
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Each string as UTF-16LE followed by a NUL character.
fn utf16z<S: AsRef<str>>(items: &[S]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for item in items {
        bytes.extend(item.as_ref().encode_utf16().flat_map(u16::to_le_bytes));
        bytes.extend_from_slice(&[0, 0]);
    }
    bytes
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// `hex:` (`REG_BINARY`) or `hex(<kind in hex>):` followed by the bytes as two lowercase
/// hex digits separated by commas, wrapped like regedit: after the comma that makes the
/// line [`MAX_HEX_CHARS`] long or longer, `\`, a line end and two spaces follow.
/// `line_len` is the length of what the line already holds (the value name).
fn write_hex(out: &mut String, mut line_len: usize, kind: u32, bytes: &[u8]) {
    let kind_prefix = if kind == REG_BINARY {
        "hex:".to_owned()
    } else {
        format!("hex({kind:x}):")
    };
    out.push_str(&kind_prefix);
    line_len += kind_prefix.len();
    for (i, byte) in bytes.iter().enumerate() {
        let _ = write!(out, "{byte:02x}");
        if i + 1 == bytes.len() {
            break;
        }
        out.push(',');
        line_len += 3;
        if line_len >= MAX_HEX_CHARS {
            out.push('\\');
            out.push_str(CRLF);
            out.push_str("  ");
            line_len = 2;
        }
    }
}
