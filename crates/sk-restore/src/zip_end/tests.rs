#![allow(clippy::unwrap_used)]

use std::io::{Cursor, Write};

use zip::read::{ArchiveOffset, Config};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use super::*;
use crate::tests::zip_of;

const LIMITS: Limits = Limits {
    files: 100_000,
    bytes: 64 << 20,
};

/// What a ZIP64 record at the end says.
pub(crate) struct End64 {
    pub files: u64,
    pub bytes: u64,
    pub start: u64,
}

/// `zip`, which has no comment, with a ZIP64 record that `change` has changed.
pub(crate) fn zip64(zip: &[u8], change: impl FnOnce(&mut End64)) -> Vec<u8> {
    let (directory, end) = zip.split_at(zip.len() - END_BYTES);
    let mut values = End64 {
        files: u16_at(end, 10).into(),
        bytes: u32_at(end, 12),
        start: u32_at(end, 16),
    };
    change(&mut values);
    let mut large = directory.to_vec();
    large.extend_from_slice(END64);
    large.extend_from_slice(&44u64.to_le_bytes());
    large.extend_from_slice(&[45, 0, 45, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    for number in [values.files, values.files, values.bytes, values.start] {
        large.extend_from_slice(&number.to_le_bytes());
    }
    large.extend_from_slice(LOCATOR);
    large.extend_from_slice(&[0; 4]);
    large.extend_from_slice(&(directory.len() as u64).to_le_bytes());
    large.extend_from_slice(&1u32.to_le_bytes());
    large.extend_from_slice(&end[..8]);
    large.extend_from_slice(&[0xff; 12]);
    large.extend_from_slice(&[0; 2]);
    large
}

fn with_comment(zip: &[u8], comment: &[u8]) -> Vec<u8> {
    let mut zip = zip[..zip.len() - 2].to_vec();
    zip.extend_from_slice(&u16::try_from(comment.len()).unwrap().to_le_bytes());
    zip.extend_from_slice(comment);
    zip
}

fn small() -> Vec<u8> {
    zip_of(&[("a", b"a"), ("b", b"b")])
}

fn is_valid(zip: &[u8], limits: Limits) -> bool {
    check(&mut Cursor::new(zip), limits).is_ok()
}

/// If the end is valid, the crate must have taken the same one. Returns whether it is.
fn is_same_for_the_crate(zip: &[u8]) -> bool {
    if !is_valid(zip, LIMITS) {
        return false;
    }
    let checked = find(&mut Cursor::new(zip)).unwrap().unwrap();
    let config = Config {
        archive_offset: ArchiveOffset::Known(0),
    };
    if let Ok(archive) = ZipArchive::with_config(config, Cursor::new(zip)) {
        assert_eq!(archive.central_directory_start(), checked.start);
        assert!(archive.len() as u64 <= checked.files);
    }
    true
}

#[test]
fn usual_archives_are_valid() {
    let small = small();
    let large = zip64(&small, |_| {});
    for zip in [
        zip_of(&[]),
        with_comment(&small, b"text"),
        with_comment(&large, &[b'x'; 0xffff]),
        [&small[..], b"more"].concat(),
        small,
        large,
    ] {
        assert!(is_same_for_the_crate(&zip));
    }
}

/// More than 65,535 files: the crate writes the ZIP64 record itself, as for a backup.
#[test]
fn an_archive_with_many_files_is_valid() {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for file in 0..66_000 {
        zip.start_file(file.to_string(), options).unwrap();
    }
    zip.write_all(b"x").unwrap();
    let zip = zip.finish().unwrap().into_inner();
    assert!(is_same_for_the_crate(&zip));
    let files = |files| Limits { files, ..LIMITS };
    assert!(is_valid(&zip, files(66_000)) && !is_valid(&zip, files(65_999)));
}

#[test]
fn the_list_must_be_there_and_fit_the_limits() {
    let small = small();
    let length = find(&mut Cursor::new(&small)).unwrap().unwrap().bytes;
    for zip in [small.clone(), zip64(&small, |_| {})] {
        for (files, bytes, expected) in [
            (2, length, true),
            (1, length, false),
            (2, length - 1, false),
        ] {
            assert_eq!(is_valid(&zip, Limits { files, bytes }), expected);
        }
    }
    let all = Limits {
        files: u64::MAX,
        bytes: u64::MAX,
    };
    let changes: [fn(&mut End64); 7] = [
        |end| end.files = 3,
        |end| end.files = u64::MAX,
        |end| end.bytes = u64::MAX,
        |end| (end.files, end.bytes) = (1 << 40, 46 << 40),
        |end| (end.bytes, end.start) = (end.bytes + end.start, 0),
        |end| end.start += 1,
        |end| (end.bytes, end.start) = (end.bytes + 1, u64::MAX),
    ];
    for change in changes {
        assert!(!is_valid(&zip64(&small, change), all));
    }
    for short in 0..END_BYTES {
        assert!(!is_valid(&small[small.len() - short..], all));
    }
}

/// Another record, before or after the real one, does not get past the check.
#[test]
fn the_crate_cannot_take_another_record() {
    let small = small();
    let forged = zip64(&small, |end| end.files = 1 << 40);
    let end = &small[small.len() - END_BYTES..];
    // The last one counts: a comment and trailing bytes may have one.
    assert!(!is_same_for_the_crate(&with_comment(&small, &forged)));
    assert!(!is_same_for_the_crate(&[&small[..], &forged].concat()));
    // One whose comment does not end in the file is none.
    let mut cut = end.to_vec();
    cut[END_BYTES - 1] = 1;
    assert!(is_same_for_the_crate(&with_comment(&small, &cut)));
    // A wrong last one: the crate would go on to the forged one before it.
    let mut wrong = end.to_vec();
    wrong[4] = 1;
    assert!(!is_same_for_the_crate(&[&forged[..], &wrong].concat()));
    // A right last one after it.
    let hidden = zip_of(&[("a", &forged)]);
    assert!(is_same_for_the_crate(&hidden));
}

/// Whatever byte near the end is wrong, both see the same record or it is refused.
#[test]
fn changed_bytes_do_not_make_a_difference() {
    let small = small();
    for good in [
        small.clone(),
        zip64(&small, |_| {}),
        with_comment(&zip64(&small, |_| {}), &small),
    ] {
        let mut valid = 0;
        for at in 0..good.len() {
            for change in [1, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[at] ^= change;
                valid += usize::from(is_same_for_the_crate(&bad));
            }
        }
        assert!(valid > 0);
    }
}
