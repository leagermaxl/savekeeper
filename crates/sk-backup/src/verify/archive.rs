//! Reads back a `zip` container.

use std::cell::RefCell;
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use sk_core::path::to_extended;
use sk_core::CancellationToken;
use zip::read::ZipReadOptions;
use zip::result::ZipError;
use zip::ZipArchive;

use super::raw_file::RawFile;
use super::{Contents, OpenError, Opener, Unknown, VerifyError};
use crate::sink::{local_header_matches, CommonFields, Layout, ZIP_CONFIG};

/// One open file for the library and the checks here: they read the same places.
#[derive(Clone)]
struct Shared(Rc<RefCell<RawFile>>);

impl Read for Shared {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.borrow_mut().read(buf)
    }
}

impl Seek for Shared {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.borrow_mut().seek(to)
    }
}

/// A `zip` file with a saved backup.
pub(super) struct Archive {
    path: PathBuf,
    /// `None` if it has no readable directory.
    zip: Option<ZipArchive<Shared>>,
    /// The same file.
    file: Shared,
    /// What the directory says about every entry; empty if it is damaged.
    fields: Vec<CommonFields>,
    /// Entries of the archive that the manifest has.
    known: Vec<bool>,
}

impl Archive {
    /// Opens the archive. A damaged one is no error here: nothing is found in it then.
    pub fn open(path: &Path, opener: Opener<'_>) -> Result<Self, OpenError> {
        let file = Shared(Rc::new(RefCell::new(opener.open(path, &mut None)?)));
        let zip = match ZipArchive::with_config(ZIP_CONFIG, file.clone()) {
            Ok(zip) => Some(zip),
            Err(e) => match OpenError::from(e) {
                OpenError::Damaged => None,
                e => return Err(e),
            },
        };
        Ok(Self {
            path: path.to_path_buf(),
            known: vec![false; zip.as_ref().map_or(0, ZipArchive::len)],
            zip,
            file,
            fields: Vec::new(),
        })
    }

    /// Whether the end of the file is what was written, byte for byte. If so, the local
    /// headers are compared with the directory from now on.
    pub fn has_layout(&mut self, layout: &Layout) -> io::Result<bool> {
        if !layout.matches(&mut self.file)? {
            return Ok(false);
        }
        self.fields = layout.common_fields(&mut self.file)?;
        Ok(self.fields.len() == self.known.len())
    }

    /// Whether the archive has the directory `layout`, which is `before` with the file
    /// `archive_path` added at the end.
    pub fn has_added(
        &mut self,
        before: &Layout,
        layout: &Layout,
        archive_path: &str,
    ) -> io::Result<bool> {
        let is_last = self.zip.as_ref().is_some_and(|zip| {
            zip.index_for_name(archive_path)
                .is_some_and(|index| index + 1 == zip.len())
        });
        Ok(is_last && self.has_layout(layout)? && layout.starts_with(before, &mut self.file)?)
    }

    fn has_duplicates(&self) -> bool {
        self.zip
            .as_ref()
            .is_some_and(ZipArchive::has_duplicate_names)
    }

    /// Names that are in the directory more than once. The library keeps only one entry
    /// of a name, so the directory is read again.
    fn duplicates(&self) -> io::Result<Vec<String>> {
        let Some(zip) = self.zip.as_ref().filter(|_| self.has_duplicates()) else {
            return Ok(Vec::new());
        };
        let mut file = BufReader::new(std::fs::File::open(to_extended(&self.path))?);
        file.seek(SeekFrom::Start(zip.central_directory_start()))?;
        let mut names = HashSet::new();
        let mut duplicates = Vec::new();
        loop {
            let mut signature = [0; 4];
            file.read_exact(&mut signature)?;
            if signature != *b"PK\x01\x02" {
                return Ok(duplicates);
            }
            let mut header = [0; 42];
            file.read_exact(&mut header)?;
            let length = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
            let mut name = vec![0; length(24).into()];
            file.read_exact(&mut name)?;
            // The extra field and the comment.
            skip(&mut file, u64::from(length(26)) + u64::from(length(28)))?;
            if !names.insert(name.clone()) {
                duplicates.push(String::from_utf8_lossy(&name).into_owned());
            }
        }
    }
}

fn skip(file: &mut impl BufRead, bytes: u64) -> io::Result<()> {
    io::copy(&mut file.take(bytes), &mut io::sink()).map(drop)
}

impl From<ZipError> for OpenError {
    fn from(e: ZipError) -> Self {
        match e {
            // The library reports damage as I/O errors too, but not with a code of the OS.
            ZipError::Io(e) if e.raw_os_error().is_some() => Self::Os(e),
            _ => Self::Damaged,
        }
    }
}

impl Contents for Archive {
    fn open(&mut self, archive_path: &str) -> Result<Box<dyn Read + '_>, OpenError> {
        // With a duplicate name this check would refuse every entry.
        let strict = !self.has_duplicates();
        let zip = self.zip.as_mut().ok_or(OpenError::Damaged)?;
        let index = zip.index_for_name(archive_path).ok_or(OpenError::Damaged)?;
        if let Some(known) = self.known.get_mut(index) {
            *known = true;
        }
        // Other programs read the header before the data, not the directory.
        if let Some(fields) = self.fields.get(index) {
            let entry = zip.by_index_data(index)?;
            let (start, name) = (entry.header_start(), entry.name_raw());
            if !local_header_matches(&mut self.file, start, fields, name)? {
                return Err(OpenError::Damaged);
            }
        }
        let options = ZipReadOptions::new().enforce_header_consistency(strict);
        Ok(Box::new(zip.by_index_with_options(index, options)?))
    }

    fn has_folder(&mut self, archive_path: &str) -> bool {
        self.open(&format!("{archive_path}/")).is_ok()
    }

    fn check_access(&self) -> io::Result<()> {
        std::fs::File::open(to_extended(&self.path))?
            .read(&mut [0])
            .map(drop)
    }

    fn unknown(
        &mut self,
        _: &CancellationToken,
        found: &mut dyn FnMut(Unknown, &str),
    ) -> Result<(), VerifyError> {
        // The directory was read a moment ago; if it cannot be read now, so much is known.
        let duplicates = self
            .duplicates()
            .unwrap_or_else(|_| vec![super::DIRECTORY.to_owned()]);
        for name in duplicates {
            found(Unknown::Mismatch, &name);
        }
        let names = self.zip.iter().flat_map(ZipArchive::file_names_raw);
        for (name, known) in names.zip(&self.known) {
            if !known {
                found(Unknown::Mismatch, &String::from_utf8_lossy(name));
            }
        }
        Ok(())
    }
}
