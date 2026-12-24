//! `zip` container (SPEC-10 §4.3, NFR-10-01, NFR-10-03, NFR-10-04).
//!
//! - Method: `Stored` for already compressed formats and at level 0, else
//!   `Deflated` at `compression_level`.
//! - zip64 headers for entries from 2 GiB on; the archive itself switches to
//!   zip64 records when needed.
//! - Names are UTF-8; non-ASCII names get the EFS flag (bit 11). An ASCII name
//!   reads the same in UTF-8 and in CP437, so it needs none.
//! - Times: the DOS time in local time (as Explorer and Info-ZIP expect), the
//!   extended timestamp (0x5455, Unix seconds) and the NTFS field (0x000a,
//!   `FILETIME`, 100 ns). Attributes: MS-DOS external attributes.

use std::fs::OpenOptions;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::mem;
use std::path::Path;
use std::sync::atomic::Ordering;

use sk_core::path::to_extended;
use sk_core::CancellationToken;
use time::{OffsetDateTime, UtcOffset};
use zip::result::ZipError;
use zip::write::{FullFileOptions, SimpleFileOptions};
use zip::{CompressionMethod, DateTime, System, ZipWriter};

use super::zip_file::{Persist, Tracked, ZipFile};
use super::zip_layout::{Layout, CONFIG};
use super::{
    attribute_bits, copy, file_time, not_replaceable, validate_path, ArchiveSink, SinkEntry,
    SinkError, ATTR_DIRECTORY, COPY_BUFFER,
};

/// Extensions of already compressed formats, written `Stored` (NFR-10-01).
const STORED_EXTENSIONS: [&str; 11] = [
    "zip", "7z", "rar", "jpg", "png", "mp4", "mkv", "mp3", "gz", "zst", "pak",
];

/// Entries of at least this expected size get zip64 headers. Below 4 GiB, so
/// that a file growing while it is read still fits.
const LARGE_FILE_BYTES: u64 = 2 << 30;

/// Writes a `zip` archive.
pub(crate) struct ZipSink<W: Write + Seek = ZipFile> {
    state: State<W>,
    /// The last file, if nothing was added after it.
    last_file: Option<String>,
    compression_level: u8,
    buf: Vec<u8>,
}

/// Whether files can be added.
enum State<W: Write + Seek> {
    Open(Box<ZipWriter<Tracked<W>>>),
    /// Complete and on the disk.
    Sealed {
        file: W,
        layout: Layout,
        size: u64,
    },
    /// Closed, or an error left the archive in an unknown state.
    Unusable,
}

impl ZipSink {
    /// Creates a new archive file at `path` (never overwrites one) with the
    /// `compression_level` of `BackupOptions` (0..=9).
    pub fn create(path: &Path, compression_level: u8) -> Result<Self, SinkError> {
        let file = not_replaceable(OpenOptions::new().read(true).write(true).create_new(true))
            .open(to_extended(path))
            .map_err(SinkError::Target)?;
        Ok(Self::new(ZipFile::new(file), compression_level))
    }
}

impl<W: Read + Write + Seek> ZipSink<W> {
    /// A sink over any seekable writer.
    pub fn new(inner: W, compression_level: u8) -> Self {
        Self {
            state: State::Open(Box::new(ZipWriter::new(Tracked::new(inner)))),
            last_file: None,
            compression_level: compression_level.min(9),
            buf: vec![0; COPY_BUFFER],
        }
    }

    /// Completes the archive and returns the writer.
    #[cfg(test)]
    pub fn finish_into_inner(self) -> Result<W, SinkError> {
        match self.state {
            State::Open(writer) => writer.finish().map(|t| t.inner).map_err(target),
            State::Sealed { file, .. } => Ok(file),
            State::Unusable => Err(unusable()),
        }
    }

    /// The file of a sealed archive.
    #[cfg(test)]
    pub fn sealed_file(&mut self) -> Option<&mut W> {
        match &mut self.state {
            State::Sealed { file, .. } => Some(file),
            _ => None,
        }
    }

    /// The writer, if files can be added.
    fn writer(&mut self) -> Result<&mut ZipWriter<Tracked<W>>, SinkError> {
        match &mut self.state {
            State::Open(writer) => Ok(writer),
            _ => Err(unusable()),
        }
    }

    /// Options of an entry: method, times, attributes, zip64.
    fn options(&self, entry: &SinkEntry<'_>, dir: bool) -> FullFileOptions<'static, 'static> {
        let mut attrs = attribute_bits(entry.attributes);
        let method = if dir {
            attrs |= ATTR_DIRECTORY;
            CompressionMethod::Stored
        } else {
            method_for(entry.archive_path, self.compression_level)
        };
        let level =
            (method == CompressionMethod::Deflated).then_some(i64::from(self.compression_level));
        let mut options = SimpleFileOptions::default()
            .system(System::Dos)
            .external_attributes(attrs)
            .compression_method(method)
            .compression_level(level)
            .last_modified_time(entry.mtime.map_or(DateTime::DEFAULT, dos_time))
            .large_file(!dir && entry.size_hint >= LARGE_FILE_BYTES)
            .into_full_options();
        let Some(mtime) = entry.mtime else {
            return options;
        };
        // A failure (extra data too long) only loses the precise times.
        let unix = |t: OffsetDateTime| u32::try_from(t.unix_timestamp()).ok();
        if let Some(m) = unix(mtime) {
            let ctime = entry.ctime.and_then(unix);
            if let Ok(o) = options
                .clone()
                .with_extended_timestamp(Some(m), None, ctime)
            {
                options = o;
            }
        }
        if let Some(m) = file_time(mtime) {
            // NTFS field 0x000a; the access time is the modification time.
            let c = entry.ctime.and_then(file_time).unwrap_or(m);
            if let Ok(o) = options.clone().with_ntfs_times(m, m, c) {
                options = o;
            }
        }
        options
    }
}

impl<W: Read + Write + Seek + Persist + Send> ArchiveSink for ZipSink<W> {
    fn add_file(
        &mut self,
        entry: &SinkEntry<'_>,
        content: &mut dyn Read,
        cancel: &CancellationToken,
    ) -> Result<u64, SinkError> {
        validate_path(entry.archive_path)?;
        if cancel.is_cancelled() {
            return Err(SinkError::Cancelled);
        }
        let options = self.options(entry, false);
        let State::Open(writer) = &mut self.state else {
            return Err(unusable());
        };
        writer
            .start_file(entry.archive_path, options)
            .map_err(|e| start_error(e, entry.archive_path))?;
        let result = copy(content, writer, &mut self.buf, cancel);
        if result.is_err() {
            writer.abort_file().map_err(target)?;
        } else {
            self.last_file = Some(entry.archive_path.to_owned());
        }
        result
    }

    fn add_dir(&mut self, entry: &SinkEntry<'_>) -> Result<(), SinkError> {
        validate_path(entry.archive_path)?;
        let options = self.options(entry, true);
        self.last_file = None;
        self.writer()?
            .add_directory(entry.archive_path, options)
            .map_err(|e| start_error(e, entry.archive_path))
    }

    fn size(&self) -> u64 {
        match &self.state {
            State::Open(writer) => writer.get_ref().map_or(0, |tracked| tracked.position),
            State::Sealed { size, .. } => *size,
            State::Unusable => 0,
        }
    }

    fn seal(&mut self) -> Result<u64, SinkError> {
        let mut writer = match mem::replace(&mut self.state, State::Unusable) {
            State::Open(writer) => writer,
            sealed @ State::Sealed { .. } => {
                self.state = sealed;
                return Ok(self.size());
            }
            State::Unusable => return Err(unusable()),
        };
        // Completes the last file; no name is empty. After that only the directory is
        // written, and what is on the disk is compared with it.
        match writer.hide_file("") {
            Ok(()) | Err(ZipError::FileNotFound) => {}
            Err(e) => return Err(target(e)),
        }
        if let Some(tracked) = writer.get_ref() {
            tracked.sealing.store(true, Ordering::Relaxed);
        }
        let archive = writer.finish_into_readable().map_err(target)?;
        let start = archive.central_directory_start();
        let Tracked { inner, tail, .. } = archive.into_inner();
        let mut file = inner;
        let layout = tail.layout(start).ok_or_else(|| {
            SinkError::Target(io::Error::other("the archive has no known directory"))
        })?;
        let size = file.seek(SeekFrom::End(0)).map_err(SinkError::Target)?;
        file.persist().map_err(SinkError::Target)?;
        self.state = State::Sealed { file, layout, size };
        Ok(size)
    }

    fn reopen(&mut self) -> Result<(), SinkError> {
        let (mut file, layout, size) = match mem::replace(&mut self.state, State::Unusable) {
            State::Sealed { file, layout, size } => (file, layout, size),
            state => {
                self.state = state;
                return self.writer().map(drop);
            }
        };
        // Checked first: with a damaged directory the new data could go over saved files,
        // and a writer completes the archive even when it is dropped.
        let matches = layout.matches(&mut file);
        if !matches!(matches, Ok(true)) {
            self.state = State::Sealed { file, layout, size };
            matches.map_err(SinkError::Target)?;
            return Err(SinkError::Damaged);
        }
        let writer = ZipWriter::new_append_with_config(CONFIG, Tracked::new(file));
        let writer = writer.map_err(target)?;
        self.state = State::Open(Box::new(writer));
        Ok(())
    }

    fn retract(&mut self, archive_path: &str) -> Result<(), SinkError> {
        // Only the last one: what follows a file cannot be written again.
        if self.last_file.as_deref() == Some(archive_path) {
            self.writer()?.abort_file().map_err(target)?;
            self.last_file = None;
        }
        Ok(())
    }

    fn layout(&self) -> Option<Layout> {
        match &self.state {
            State::Sealed { layout, .. } => Some(*layout),
            _ => None,
        }
    }

    fn finish(mut self: Box<Self>) -> Result<u64, SinkError> {
        self.seal()
    }
}

/// Nothing can be written any more.
fn unusable() -> SinkError {
    SinkError::Target(io::Error::other("the archive is closed"))
}

/// Method for a file: `Stored` for compressed formats and at level 0 (NFR-10-01).
pub(super) fn method_for(archive_path: &str, compression_level: u8) -> CompressionMethod {
    let name = archive_path.rsplit('/').next().unwrap_or(archive_path);
    let compressed = name.rsplit_once('.').is_some_and(|(_, ext)| {
        STORED_EXTENSIONS
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    });
    if compression_level == 0 || compressed {
        CompressionMethod::Stored
    } else {
        CompressionMethod::Deflated
    }
}

/// DOS date and time of `t` in local time; 1980-01-01 outside 1980..=2107.
pub(super) fn dos_time(t: OffsetDateTime) -> DateTime {
    let offset = UtcOffset::local_offset_at(t).unwrap_or(UtcOffset::UTC);
    let local = t.to_offset(offset);
    u16::try_from(local.year())
        .ok()
        .and_then(|year| {
            DateTime::from_date_and_time(
                year,
                u8::from(local.month()),
                local.day(),
                local.hour(),
                local.minute(),
                local.second(),
            )
            .ok()
        })
        .unwrap_or(DateTime::DEFAULT)
}

/// Errors of `start_file`/`add_directory`: a duplicate name or a write error.
fn start_error(e: ZipError, path: &str) -> SinkError {
    match e {
        ZipError::Io(e) => SinkError::Target(e),
        ZipError::InvalidArchive(msg) if msg.contains("Duplicate") => {
            SinkError::Duplicate(path.to_owned())
        }
        other => SinkError::Target(io::Error::other(other)),
    }
}

/// Any other zip error: the archive cannot be written.
fn target(e: ZipError) -> SinkError {
    match e {
        ZipError::Io(e) => SinkError::Target(e),
        other => SinkError::Target(io::Error::other(other)),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use zip::ZipArchive;

    use super::*;

    fn entry(archive_path: &str) -> SinkEntry<'_> {
        SinkEntry {
            archive_path,
            size_hint: 0,
            mtime: None,
            ctime: None,
            attributes: &[],
            last: false,
        }
    }

    /// Fails after some content that cannot be compressed.
    struct Failing(u32, usize);

    impl Read for Failing {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.1 = self
                .1
                .checked_sub(1)
                .ok_or_else(|| io::Error::other("bad sector"))?;
            for byte in buf.iter_mut() {
                self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *byte = (self.0 >> 24) as u8;
            }
            Ok(buf.len())
        }
    }

    /// Files are added to a sealed archive that ends with what a failed file left.
    #[test]
    fn reopened_archive_keeps_what_was_in_it() {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        std::fs::create_dir_all(&target).unwrap();
        let dir = tempfile::tempdir_in(target).unwrap();
        let cancel = CancellationToken::new();
        for failed_reads in [0, 1, 3] {
            let path = dir.path().join(format!("{failed_reads}.zip"));
            let mut sink = ZipSink::create(&path, 6).unwrap();
            sink.add_file(&entry("a"), &mut &b"first"[..], &cancel)
                .unwrap();
            let failed = sink.add_file(&entry("b"), &mut Failing(1, failed_reads), &cancel);
            assert!(matches!(failed, Err(SinkError::Source(_))));
            let size = sink.seal().unwrap();
            assert_eq!(size, std::fs::metadata(&path).unwrap().len());
            assert_eq!(sink.seal().unwrap(), size, "nothing to do");
            let sealed = sink.layout().unwrap();
            let refused = sink.add_file(&entry("c"), &mut &b"x"[..], &cancel);
            assert!(matches!(refused, Err(SinkError::Target(_))));

            for name in ["c", "d"] {
                sink.reopen().unwrap();
                sink.retract("other").unwrap();
                sink.retract("c").unwrap();
                sink.add_file(&entry(name), &mut name.as_bytes(), &cancel)
                    .unwrap();
                sink.seal().unwrap();
                let mut file = std::fs::File::open(&path).unwrap();
                let layout = sink.layout().unwrap();
                assert!(layout.matches(&mut file).unwrap());
                assert!(!sealed.matches(&mut file).unwrap());
                assert!(layout.starts_with(&sealed, &mut file).unwrap());
                let fields = layout.common_fields(&mut file).unwrap();
                assert_eq!(fields.len(), 2);
                let mut archive = ZipArchive::with_config(CONFIG, file).unwrap();
                assert_eq!(archive.len(), 2, "the one before is gone");
                for (name, content) in [("a", "first"), (name, name)] {
                    let mut read = String::new();
                    let mut file = archive.by_name(name).unwrap();
                    file.read_to_string(&mut read).unwrap();
                    assert_eq!(read, content);
                }
            }
            Box::new(sink).finish().unwrap();
        }
    }
}
