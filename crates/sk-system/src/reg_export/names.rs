//! Names of the keys and values in a `.reg` file, as `reg.exe export` writes it (SPEC-06 §4.5).
//!
//! The file is read as a stream: that of a large branch does not fit into memory well. The data
//! is skipped, but it has to be understood: a string may have line breaks, and a line of it may
//! look like a key or a value.

use std::io::{self, ErrorKind, Read, Seek, SeekFrom};

use sk_core::CancellationToken;

use crate::error::ExportError;

const BOM: u16 = 0xFEFF;
const LF: u16 = b'\n' as u16;
const CR: u16 = b'\r' as u16;
const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const EQUALS: u16 = b'=' as u16;
const DEFAULT: u16 = b'@' as u16;
const OPEN: u16 = b'[' as u16;
const CLOSE: u16 = b']' as u16;

/// Bytes read at once.
const BUFFER: usize = 64 * 1024;

/// Every file ends with an empty line, also if the last key has no values: CR LF CR LF.
const END: [u8; 8] = [0x0D, 0, 0x0A, 0, 0x0D, 0, 0x0A, 0];

/// Whether the file ends as `reg.exe` ends it. If not, it was cut, maybe inside of the last
/// value. The position is at the start afterwards.
pub(super) fn has_end(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    let mut end = Vec::new();
    let len = file.seek(SeekFrom::End(0))?;
    file.seek(SeekFrom::Start(len.saturating_sub(END.len() as u64)))?;
    file.read_to_end(&mut end)?;
    file.rewind()?;
    Ok(end == END)
}

/// A line of the file that has a name, in UTF-16.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Name {
    /// `[HKEY_…\key]`, without the brackets.
    Key(Vec<u16>),
    /// `"name"=…`, unescaped; empty for `@=…`.
    Value(Vec<u16>),
}

/// Reads the names in their order. Lines of an unknown form are skipped.
pub(super) struct Names<'a, R> {
    source: R,
    cancel: &'a CancellationToken,
    buffer: Vec<u8>,
    at: usize,
    filled: usize,
}

impl<'a, R: Read> Names<'a, R> {
    pub(super) fn new(source: R, cancel: &'a CancellationToken) -> Self {
        Self {
            source,
            cancel,
            buffer: vec![0; BUFFER],
            at: 0,
            filled: 0,
        }
    }

    /// The next name; `None` at the end of the file.
    pub(super) fn next(&mut self) -> Result<Option<Name>, ExportError> {
        while let Some(unit) = self.unit()? {
            match unit {
                BOM | CR | LF => {}
                OPEN => {
                    if let Some(key) = self.key()? {
                        return Ok(Some(Name::Key(key)));
                    }
                }
                DEFAULT => {
                    if self.data()? {
                        return Ok(Some(Name::Value(Vec::new())));
                    }
                }
                QUOTE => {
                    let mut name = Vec::new();
                    if self.quoted(|unit| name.push(unit))? && self.data()? {
                        return Ok(Some(Name::Value(name)));
                    }
                }
                other => self.skip_line(other)?,
            }
        }
        Ok(None)
    }

    /// The rest of a line with a key. A `]` may be a part of its name.
    fn key(&mut self) -> Result<Option<Vec<u16>>, ExportError> {
        let mut line = Vec::new();
        while let Some(unit) = self.unit()? {
            if matches!(unit, CR | LF) {
                break;
            }
            line.push(unit);
        }
        Ok((line.pop() == Some(CLOSE)).then_some(line))
    }

    /// Skips `=` and the data after a name; `false` if there is something else.
    fn data(&mut self) -> Result<bool, ExportError> {
        match self.unit()? {
            Some(EQUALS) => {}
            Some(other) => {
                self.skip_line(other)?;
                return Ok(false);
            }
            None => return Ok(false),
        }
        match self.unit()? {
            Some(QUOTE) => self.quoted(|_| {}),
            Some(other) => {
                self.skip_line(other)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// The rest of a quoted text, unescaped; `false` if it has no end.
    fn quoted(&mut self, mut take: impl FnMut(u16)) -> Result<bool, ExportError> {
        while let Some(unit) = self.unit()? {
            match unit {
                QUOTE => return Ok(true),
                BACKSLASH => match self.unit()? {
                    Some(unit) => take(unit),
                    None => return Ok(false),
                },
                unit => take(unit),
            }
        }
        Ok(false)
    }

    /// Skips the rest of a line that starts with `first`, and the lines that continue it after a
    /// backslash at the end, as in long hexadecimal data.
    fn skip_line(&mut self, first: u16) -> Result<(), ExportError> {
        let mut last = first;
        while let Some(unit) = self.unit()? {
            match unit {
                LF if last != BACKSLASH => break,
                CR => {}
                unit => last = unit,
            }
        }
        Ok(())
    }

    fn unit(&mut self) -> Result<Option<u16>, ExportError> {
        if self.filled - self.at < 2 && !self.fill()? {
            return Ok(None);
        }
        let unit = [self.buffer[self.at], self.buffer[self.at + 1]];
        self.at += 2;
        Ok(Some(u16::from_le_bytes(unit)))
    }

    /// Reads on until there is a whole unit; `false` at the end of the file.
    fn fill(&mut self) -> Result<bool, ExportError> {
        if self.cancel.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        self.buffer.copy_within(self.at..self.filled, 0);
        self.filled -= self.at;
        self.at = 0;
        while self.filled < 2 {
            match self.source.read(&mut self.buffer[self.filled..]) {
                Ok(0) => return Ok(false),
                Ok(read) => self.filled += read,
                Err(err) if err.kind() == ErrorKind::Interrupted => {}
                Err(err) => return Err(err.into()),
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives one byte at a time.
    struct Slow<'a>(&'a [u8]);

    impl Read for Slow<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let len = buf.len().min(1);
            self.0.read(&mut buf[..len])
        }
    }

    fn names(text: &str) -> Vec<(char, String)> {
        let bytes = super::super::reg_file::encode_reg_file(text);
        let cancel = CancellationToken::new();
        let mut names = Names::new(Slow(&bytes), &cancel);
        let mut out = Vec::new();
        while let Some(name) = names.next().unwrap() {
            out.push(match name {
                Name::Key(key) => ('k', String::from_utf16(&key).unwrap()),
                Name::Value(value) => ('v', String::from_utf16(&value).unwrap()),
            });
        }
        out
    }

    #[test]
    fn names_are_found_and_data_is_skipped() {
        let text = [
            "Windows Registry Editor Version 5.00",
            "",
            r"[HKEY_CURRENT_USER\a]b/c]",
            r#"@="default""#,
            // Escapes in a name, and one that looks like a whole value.
            r#""say \"hi\"\\"=dword:00000001"#,
            r#""\"x\"=\"y\"="="""#,
            r#""[HKEY_CURRENT_USER\\no]"="C:\\""#,
            // Text of several lines, also with an escaped quote at the end of a line.
            "\"lines\"=\"one\r\r\n[HKEY_CURRENT_USER\\\\text]\r\n\\\"text\\\"=\\\"1\\\"\r\n@=\\\"",
            "\"",
            "\"hex\"=hex:01,02,\\",
            "  03,\\",
            "  04",
            r#""empty"=hex(2):"#,
            "",
            r"[HKEY_CURRENT_USER\a]b/c\d]",
            r#""last"=dword:00000001"#,
            "",
        ]
        .join("\r\n");
        let expected = [
            ('k', r"HKEY_CURRENT_USER\a]b/c"),
            ('v', ""),
            ('v', r#"say "hi"\"#),
            ('v', r#""x"="y"="#),
            ('v', r"[HKEY_CURRENT_USER\no]"),
            ('v', "lines"),
            ('v', "hex"),
            ('v', "empty"),
            ('k', r"HKEY_CURRENT_USER\a]b/c\d"),
            ('v', "last"),
        ];
        assert_eq!(names(&text), expected.map(|(c, name)| (c, name.to_owned())));
    }

    #[test]
    fn damaged_lines_have_no_names() {
        assert_eq!(names(""), []);
        assert_eq!(names("[a\r\n\"b\"\r\n@\r\nc=\"d\"\r\n"), []);
        // The text has no end.
        assert_eq!(names("\"a\"=\"b\r\n\"c"), [('v', "a".to_owned())]);
        assert_eq!(names("\"a\"=\"b"), []);
        assert_eq!(names("\"a"), []);
    }

    #[test]
    fn a_cut_file_has_no_end() {
        let whole =
            super::super::reg_file::encode_reg_file("[a]\r\n\"b\"=hex:01,\\\r\n  02\r\n\r\n");
        let mut file = io::Cursor::new(&whole);
        assert!(has_end(&mut file).unwrap());
        assert_eq!(file.position(), 0);
        for len in 0..whole.len() {
            assert!(
                !has_end(&mut io::Cursor::new(&whole[..len])).unwrap(),
                "{len}"
            );
        }
    }

    #[test]
    fn reading_can_be_cancelled() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let result = Names::new(&b"\xFF\xFE"[..], &cancel).next();
        assert!(matches!(result, Err(ExportError::Cancelled)));
    }
}
