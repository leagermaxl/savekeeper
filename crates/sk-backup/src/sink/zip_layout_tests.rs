//! The directory of an archive before and after files are added to it, and after a failed
//! last file (SPEC-10 §4.3, T-10-11). Everything is in memory.

use std::collections::BTreeMap;
use std::io::{self, Cursor, Read, Seek, SeekFrom, Write};
use std::sync::atomic::Ordering;

use time::macros::datetime;
use zip::ZipArchive;

use super::zip_file::{Persist, Tracked};
use super::zip_layout::CommonFields;
use super::*;

const GIB: u64 = 1 << 30;
const PAGE: u64 = 1 << 16;

/// A file of any size: pages with nothing but zeros are not kept.
#[derive(Default)]
struct Sparse {
    pages: BTreeMap<u64, Vec<u8>>,
    length: u64,
    position: u64,
}

impl Sparse {
    /// Page, place in it, and how much of `length` bytes is in it.
    fn place(&self, length: usize) -> (u64, usize, usize) {
        let at = (self.position % PAGE) as usize;
        (self.position / PAGE, at, length.min(PAGE as usize - at))
    }
}

impl Read for Sparse {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.length.saturating_sub(self.position);
        let (page, at, n) = self.place(usize::try_from(left).unwrap().min(buf.len()));
        match self.pages.get(&page) {
            Some(page) => buf[..n].copy_from_slice(&page[at..at + n]),
            None => buf[..n].fill(0),
        }
        self.position += n as u64;
        Ok(n)
    }
}

impl Write for Sparse {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let (page, at, n) = self.place(buf.len());
        if self.pages.contains_key(&page) || buf[..n].iter().any(|byte| *byte != 0) {
            let page = self.pages.entry(page);
            let page = page.or_insert_with(|| vec![0; PAGE as usize]);
            page[at..at + n].copy_from_slice(&buf[..n]);
        }
        self.position += n as u64;
        self.length = self.length.max(self.position);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Sparse {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let position = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.length.checked_add_signed(n),
            SeekFrom::Current(n) => self.position.checked_add_signed(n),
        };
        self.position = position.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.position)
    }
}

impl Persist for Sparse {
    fn persist(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The same bytes, one of them changed.
struct Flipped<'a>(&'a mut Sparse, u64);

impl Read for Flipped<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let start = self.0.position;
        let n = self.0.read(buf)?;
        if let Some(at) = self.1.checked_sub(start).filter(|at| *at < n as u64) {
            buf[at as usize] ^= 1;
        }
        Ok(n)
    }
}

impl Seek for Flipped<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.0.seek(to)
    }
}

fn entry(archive_path: &str, size_hint: u64) -> SinkEntry<'_> {
    let time = Some(datetime!(2026-09-27 22:10:04.123_456_7 UTC));
    SinkEntry {
        archive_path,
        size_hint,
        mtime: time,
        ctime: time,
        attributes: &[FileAttribute::Hidden],
        last: false,
    }
}

fn add<W: Read + Write + Seek + Persist + Send>(sink: &mut ZipSink<W>, name: &str, content: &str) {
    let entry = entry(name, 0);
    let cancel = CancellationToken::new();
    sink.add_file(&entry, &mut content.as_bytes(), &cancel)
        .unwrap();
}

/// Compares every local header with the directory.
fn check_local_headers(file: &mut (impl Read + Seek), layout: &Layout) -> Vec<CommonFields> {
    let fields = layout.common_fields(file).unwrap();
    let mut archive = ZipArchive::with_config(ZIP_CONFIG, &mut *file).unwrap();
    assert_eq!(archive.len(), fields.len());
    let headers: Vec<_> = (0..archive.len())
        .map(|index| {
            let entry = archive.by_index_raw(index).unwrap();
            (entry.header_start(), entry.name_raw().to_vec())
        })
        .collect();
    for ((start, name), fields) in headers.iter().zip(&fields) {
        let same = local_header_matches(file, *start, fields, name).unwrap();
        assert!(same, "{}", String::from_utf8_lossy(name));
    }
    fields
}

/// Every kind of header this sink writes is the same in both places.
#[test]
fn local_headers_match_the_directory() {
    let cancel = CancellationToken::new();
    let mut sink = ZipSink::new(Cursor::new(Vec::new()), 6);
    let untimed = SinkEntry {
        mtime: None,
        ..entry("small", 1)
    };
    let entries = [
        untimed,
        entry("announced as large.bin", 5 * GIB),
        entry("файл.txt", 1),
        entry("stored.png", 1),
    ];
    for entry in entries {
        sink.add_file(&entry, &mut &b"content"[..], &cancel)
            .unwrap();
    }
    sink.add_dir(&entry("folder", 0)).unwrap();
    sink.seal().unwrap();
    let before = sink.layout().unwrap();
    sink.reopen().unwrap();
    add(&mut sink, "manifest.json", "{}");
    sink.seal().unwrap();
    let after = sink.layout().unwrap();
    let mut file = sink.finish_into_inner().unwrap();
    assert!(after.starts_with(&before, &mut file).unwrap());
    assert_eq!(check_local_headers(&mut file, &after).len(), 6);
}

/// `zip` writes the records of entries behind 4 GiB in another form when files are added.
#[test]
fn archive_over_4_gib_stays_the_same_when_files_are_added() {
    let cancel = CancellationToken::new();
    let mut sink = ZipSink::new(Sparse::default(), 6);
    add(&mut sink, "first.txt", "first");
    let size = 4 * GIB + 12_345;
    let large = entry("large.zip", size);
    sink.add_file(&large, &mut io::repeat(0).take(size), &cancel)
        .unwrap();
    add(&mut sink, "файл.txt", "behind 4 GiB");
    add(&mut sink, "stored.png", "behind 4 GiB");
    let large = entry("announced as large.bin", 3 * GIB);
    sink.add_file(&large, &mut &b"small"[..], &cancel).unwrap();
    sink.add_dir(&entry("empty folder", 0)).unwrap();
    sink.seal().unwrap();
    let before = sink.layout().unwrap();

    let file = sink.sealed_file().unwrap();
    assert!(before.matches(file).unwrap());
    let old = check_local_headers(file, &before);
    assert_eq!(old.len(), 6);

    // The second manifest takes the place of the first one.
    for manifest in ["{}", "{\"status\":\"verify_failed\"}"] {
        sink.reopen().unwrap();
        sink.retract("manifest.json").unwrap();
        add(&mut sink, "manifest.json", manifest);
        sink.seal().unwrap();
        let after = sink.layout().unwrap();
        let file = sink.sealed_file().unwrap();
        assert!(after.matches(file).unwrap());
        assert!(!before.matches(file).unwrap());
        assert!(after.starts_with(&before, file).unwrap());
        assert!(!before.starts_with(&after, file).unwrap(), "one is missing");
        assert_eq!(check_local_headers(file, &after).len(), 7);

        // Nothing in the old records may say something else.
        let start = ZipArchive::with_config(ZIP_CONFIG, &mut *file)
            .unwrap()
            .central_directory_start();
        let mut records = Vec::new();
        file.seek(SeekFrom::Start(start)).unwrap();
        file.read_to_end(&mut records).unwrap();
        let manifest = records.windows(13).position(|w| w == b"manifest.json");
        let end = start + manifest.unwrap() as u64 - 46;
        assert!(end - start > 6 * 46);
        for at in start..end {
            let same = after.starts_with(&before, &mut Flipped(file, at));
            assert!(!matches!(same, Ok(true)), "{}", at - start);
        }
    }
}

/// A failed last file leaves its bytes behind, and `zip` writes the directory once more,
/// at any distance from the first one, also right behind the bytes it has blanked.
#[test]
fn directory_is_known_after_a_failed_last_file() {
    let cancel = CancellationToken::new();
    let failed = |sink: &mut ZipSink<Cursor<Vec<u8>>>, length: u64| {
        let mut content = Broken(length);
        let failed = sink.add_file(&entry("failed", 0), &mut content, &cancel);
        assert!(matches!(failed, Err(SinkError::Source(_))));
    };
    for (entries, level) in [(0, 0), (1, 0), (3, 0), (3, 6), (7, 0)] {
        // More than the directory and the header of the failed file together.
        for length in 0..=(entries + 3) * 130 {
            let mut sink = ZipSink::new(Cursor::new(Vec::new()), level);
            for index in 0..entries {
                add(&mut sink, &format!("entry {index}"), "data");
            }
            failed(&mut sink, length);
            let what = format!("{entries} entries, level {level}, {length} bytes left");
            sink.seal().expect(&what);
            let before = sink.layout().unwrap();

            sink.reopen().unwrap();
            add(&mut sink, "manifest.json", "{}");
            // Also when there is a manifest already.
            failed(&mut sink, length);
            sink.seal().expect(&what);
            let after = sink.layout().unwrap();
            let mut file = sink.finish_into_inner().unwrap();
            assert!(after.matches(&mut file).unwrap(), "{what}");
            assert!(after.starts_with(&before, &mut file).unwrap(), "{what}");
            let fields = check_local_headers(&mut file, &after);
            assert_eq!(fields.len() as u64, entries + 1, "{what}");
        }
    }
}

/// Fails after some bytes that cannot be compressed.
struct Broken(u64);

impl Read for Broken {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.0 == 0 {
            return Err(io::Error::other("bad sector"));
        }
        let n = buf.len().min(self.0 as usize);
        let mut state = self.0 as u32;
        for byte in &mut buf[..n] {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *byte = (state >> 24) as u8;
        }
        self.0 -= n as u64;
        Ok(n)
    }
}

/// `zip` may seek to the place where it is already; asking for the place is no seek.
#[test]
fn directory_begins_after_the_last_seek() {
    let directory = |sink: &mut Tracked<Cursor<Vec<u8>>>| {
        sink.write_all(b"PK\x05\x06").unwrap();
        let start = sink.stream_position().unwrap() - 4;
        sink.write_all(&[0; 18]).unwrap();
        start
    };
    for to in [SeekFrom::Start(4), SeekFrom::End(0)] {
        let mut file = Tracked::new(Cursor::new(Vec::new()));
        file.sealing.store(true, Ordering::Relaxed);
        file.write_all(&[0; 4]).unwrap();
        file.seek(to).unwrap();
        let start = directory(&mut file);
        assert_eq!(start, 4);
        let layout = file.tail.layout(4).unwrap();
        assert!(layout.matches(&mut file.inner).unwrap());
        assert!(file.tail.layout(0).is_none());
    }
}
