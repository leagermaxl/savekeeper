//! The reader: UTF-16LE text as `reg.exe export` writes it.

use super::{fold, places, Key, RegFile, Scope, Unusable, Value, REG_SZ};
use crate::plan::BlockReason;

const BOM: [u8; 2] = [0xFF, 0xFE];
const HEADER: &str = "Windows Registry Editor Version 5.00";
const HIVE: &str = "HKEY_CURRENT_USER";
const REG_BINARY: u32 = 3;
const REG_DWORD: u32 = 4;
const LF: u16 = b'\n' as u16;
const CR: u16 = b'\r' as u16;
const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

type Parsed<T> = Result<T, Unusable>;

pub(super) fn parse(bytes: &[u8], scope: Scope<'_>) -> Parsed<RegFile> {
    let (units, rest) = bytes.as_chunks::<2>();
    let units: Vec<u16> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
    if !bytes.starts_with(&BOM) || !rest.is_empty() {
        return invalid("it is not UTF-16 text");
    }
    if units.contains(&0) {
        return invalid("it has a NUL character");
    }
    let mut text = Text {
        left: units.get(1..).unwrap_or_default(),
    };
    if !text.take(HEADER) || !text.take("\r\n") {
        return invalid("it has another header");
    }
    let mut file = RegFile::default();
    let mut key: Option<&mut Key> = None;
    while !text.left.is_empty() {
        if text.take("\r\n") {
            continue;
        }
        if text.take("[") {
            let path = section(text.line()?, scope)?;
            key = Some(match file.add(path) {
                Some(key) => key,
                None => return invalid("it has a key twice"),
            });
            continue;
        }
        let Some(key) = &mut key else {
            return invalid("it has a value without a key");
        };
        let value = value(&mut text)?;
        text.end()?;
        if key.values.insert(fold(&value.name), value).is_some() {
            return invalid("it has a value twice");
        }
    }
    match file.is_empty() {
        true => invalid("it has no keys"),
        false => Ok(file),
    }
}

fn invalid<T>(reason: &'static str) -> Parsed<T> {
    Err(Unusable::Invalid(reason))
}

/// The path below the hive, from a section line without its `[`.
fn section(line: &[u16], scope: Scope<'_>) -> Parsed<String> {
    let path = String::from_utf16(line).ok();
    // A `]` may be a part of a name.
    let Some(path) = path.as_deref().and_then(|path| path.strip_suffix(']')) else {
        return invalid("it has a line that is no key");
    };
    let (hive, path) = path.split_once('\\').unwrap_or((path, ""));
    if hive != HIVE {
        let is_own = hive.eq_ignore_ascii_case(HIVE) || hive.eq_ignore_ascii_case("HKCU");
        return match is_own || !hive.to_ascii_uppercase().starts_with("HK") {
            // Also `[-HKEY_…`, which deletes a key.
            true => invalid("it has a key in a form that a backup does not write"),
            false => Err(Unusable::Blocked(BlockReason::ForeignHive)),
        };
    }
    if !places::is_path(path) {
        return invalid("it has a path that no key can have");
    }
    // `reg.exe` writes the start of the path as it was asked for, so its case may be another
    // one. The result has the path that was checked.
    let depth = scope.key.split('\\').count();
    let mut names = path.split('\\');
    let start: Vec<&str> = names.by_ref().take(depth).collect();
    if fold(&start.join("\\")) != fold(scope.key) {
        return invalid("it has a key that does not belong to it");
    }
    let mut own = scope.key.to_owned();
    for name in names {
        if !scope.recursive {
            return invalid("it has a key that does not belong to it");
        }
        own.push('\\');
        own.push_str(name);
    }
    if places::is_protected(&own) {
        return Err(Unusable::Blocked(BlockReason::ProtectedLocation));
    }
    Ok(own)
}

/// `"name"=data` or `@=data`, without the end of the line.
fn value(text: &mut Text<'_>) -> Parsed<Value> {
    let name = match text.take("@") {
        true => String::new(),
        false => {
            if !text.take("\"") {
                return invalid("it has a line that is no value");
            }
            match String::from_utf16(&text.quoted()?) {
                Ok(name) if !name.is_empty() => name,
                _ => return invalid("it has a value with an impossible name"),
            }
        }
    };
    if !text.take("=") {
        return invalid("it has a line that is no value");
    }
    let (kind, data) = data(text)?;
    Ok(Value { name, kind, data })
}

fn data(text: &mut Text<'_>) -> Parsed<(u32, Vec<u8>)> {
    if text.take("\"") {
        let mut units = text.quoted()?;
        units.push(0);
        let bytes = units.into_iter().flat_map(u16::to_le_bytes);
        return Ok((REG_SZ, bytes.collect()));
    }
    if text.take("dword:") {
        let number = text.number(8, 8)?;
        return Ok((REG_DWORD, number.to_le_bytes().to_vec()));
    }
    if text.take("hex:") {
        return Ok((REG_BINARY, text.bytes()?));
    }
    if text.take("hex(") {
        let kind = text.number(1, 8)?;
        if text.take("):") {
            return Ok((kind, text.bytes()?));
        }
    }
    // Also `"name"=-`, which deletes a value.
    invalid("it has a value of an unknown form")
}

/// What is not read yet.
struct Text<'a> {
    left: &'a [u16],
}

impl<'a> Text<'a> {
    /// Skips `token` if it is next.
    fn take(&mut self, token: &str) -> bool {
        let mut left = self.left.iter();
        let found = token.encode_utf16().all(|unit| left.next() == Some(&unit));
        if found {
            self.left = left.as_slice();
        }
        found
    }

    fn next(&mut self) -> Option<u16> {
        let (first, left) = self.left.split_first()?;
        self.left = left;
        Some(*first)
    }

    /// The rest of the line, which must have an end.
    fn line(&mut self) -> Parsed<&'a [u16]> {
        let length = self.left.iter().position(|unit| matches!(*unit, CR | LF));
        let Some((line, left)) = length.and_then(|length| self.left.split_at_checked(length))
        else {
            return invalid("it ends too early");
        };
        self.left = left;
        self.end()?;
        Ok(line)
    }

    /// The end of a line.
    fn end(&mut self) -> Parsed<()> {
        match self.take("\r\n") {
            true => Ok(()),
            false => invalid("it has a line with an unknown end"),
        }
    }

    /// The rest of a string after its first quote. It may have line breaks: `reg.exe` writes
    /// every LF as CR LF.
    fn quoted(&mut self) -> Parsed<Vec<u16>> {
        let mut out = Vec::new();
        while let Some(unit) = self.next() {
            match unit {
                QUOTE => return Ok(out),
                BACKSLASH => match self.next() {
                    Some(unit @ (QUOTE | BACKSLASH)) => out.push(unit),
                    _ => return invalid("it has an unknown character after a backslash"),
                },
                CR if self.left.first() == Some(&LF) => {}
                unit => out.push(unit),
            }
        }
        invalid("it has a string without an end")
    }

    /// A hexadecimal number of `min` to `max` digits.
    fn number(&mut self, min: usize, max: usize) -> Parsed<u32> {
        let mut number = 0;
        let mut digits = 0;
        while let Some(digit) = self.left.first().and_then(|unit| digit(*unit)) {
            if digits == max {
                break;
            }
            number = number << 4 | digit;
            digits += 1;
            self.next();
        }
        match digits >= min {
            true => Ok(number),
            false => invalid("it has a damaged number"),
        }
    }

    /// `01,02,\` with the rest on the next line, indented.
    fn bytes(&mut self) -> Parsed<Vec<u8>> {
        let mut out = Vec::new();
        if self.left.first().is_none_or(|unit| *unit == CR) {
            return Ok(out);
        }
        loop {
            let byte = self.number(2, 2)?;
            out.push(byte as u8);
            if !self.take(",") {
                return Ok(out);
            }
            if self.take("\\\r\n") && !self.take("  ") {
                return invalid("it has a line that is not continued");
            }
        }
    }
}

fn digit(unit: u16) -> Option<u32> {
    char::from_u32(unit.into())?.to_digit(16)
}
