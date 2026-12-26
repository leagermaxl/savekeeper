//! What is known about an archive, and how much of an untrusted one is read.

use std::fs;
use std::io::{Cursor, Read};

use time::{Month, UtcOffset};

use super::folders::written_manifest;
use super::*;
use crate::find::scan::date_in;
use crate::find::watch::Watched;
use crate::tests::{encrypt, temp, zip_of};
use crate::zip_end::tests::zip64;

/// The list if a drive has only a file with this name and content.
fn find_file(name: &str, content: &[u8]) -> Vec<FoundBackup> {
    let dir = temp();
    fs::write(dir.path().join(name), content).unwrap();
    find_in(dir.path())
}

fn zip_with(manifest: &str) -> Vec<u8> {
    zip_of(&[("a", b"a"), ("manifest.json", manifest.as_bytes())])
}

/// Year, month, day, hour and minute in the time zone of this computer.
fn local(date: OffsetDateTime) -> (i32, Month, u8, u8, u8) {
    let offset = UtcOffset::local_offset_at(date).unwrap_or(UtcOffset::UTC);
    let date = date.to_offset(offset);
    let (year, month, day) = date.to_calendar_date();
    (year, month, day, date.hour(), date.minute())
}

const NAME: &str = "SaveKeeper-DESKTOP-01-20261225-1420.zip";
const NAME_DATE: (i32, Month, u8, u8, u8) = (2026, Month::December, 25, 14, 20);

/// It is in the list with nothing but the date of its name.
fn assert_without_details(content: &[u8]) {
    let found = find_file(NAME, content);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].finished_at.map(local), Some(NAME_DATE));
    assert_eq!((&found[0].machine, found[0].status), (&None, None));
    assert_eq!(found[0].size, content.len() as u64);
    assert!(!found[0].encrypted);
}

#[test]
fn a_zip_is_described_by_its_manifest() {
    let content = zip_with(&written_manifest());
    let found = find_file(NAME, &content);
    assert_eq!(found.len(), 1);
    let backup = &found[0];
    assert_eq!(backup.size, content.len() as u64);
    assert_eq!(
        backup.finished_at.map(OffsetDateTime::unix_timestamp),
        Some(1_790_606_517)
    );
    assert_eq!(backup.machine.as_deref(), Some("DESKTOP-01"));
    assert_eq!(backup.status, Some(BackupStatus::Complete));
    assert!(!backup.encrypted);
}

/// No passphrase is asked for, and no key is derived: this header would need 4 GiB.
#[test]
fn an_encrypted_backup_has_the_date_of_its_name() {
    let encrypted = encrypt(&zip_with(&written_manifest()));
    let slow = b"age-encryption.org/v1\n-> scrypt AAAAAAAAAAAAAAAAAAAAAA 22\nAAAA\n--- AAAA\n";
    for content in [&encrypted[..], slow] {
        let found = find_file(&format!("{NAME}.age"), content);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].finished_at.map(local), Some(NAME_DATE));
        assert!(found[0].encrypted && found[0].machine.is_none() && found[0].status.is_none());
    }
    let undated = &find_file("mine.zip.age", &encrypted)[0];
    assert!(undated.encrypted && undated.finished_at.is_none());
}

#[test]
fn other_archives_are_skipped() {
    for content in [
        &b""[..],
        b"text",
        &zip_of(&[]),
        &zip_of(&[("a", b"a")]),
        &zip_with(r#"{"name":"x"}"#),
        &zip_with(r#"{"format":"other"}"#),
        &zip_with(r#"{"format":[]}"#),
        &zip_with(r#"{"format":5,"status":"complete"}"#),
        &zip_with("[]"),
    ] {
        assert!(find_file(NAME, content).is_empty());
        assert!(find_file("x.zip.age", content).is_empty());
    }
}

#[test]
fn damaged_backups_are_shown_without_details() {
    let content = zip_with(&written_manifest());
    assert_without_details(&content[..content.len() - 30]);
    // The manifest itself: its first bytes follow its name in the archive.
    let name = b"manifest.json";
    let at = content.windows(name.len()).position(|part| part == name);
    let mut changed = content.clone();
    changed[at.unwrap() + name.len()..][..40].fill(0xff);
    assert_without_details(&changed);
    // No JSON before it is known what it is.
    for manifest in ["", "{", r#"{"form"#, r#"{"schema_version":1,"#, "\0\0\0\0"] {
        assert_without_details(&zip_with(manifest));
    }
}

/// The program would end if the memory for these files was reserved.
#[test]
fn a_forged_number_of_files_is_not_believed() {
    let content = zip_with(&written_manifest());
    let is_large = |zip: &[u8]| find_file(NAME, zip)[0].machine.is_some();
    assert!(is_large(&zip64(&content, |_| {})));
    assert_without_details(&zip64(&content, |end| end.files = 1 << 40));
    assert_without_details(&zip64(&content, |end| {
        (end.files, end.bytes) = (1 << 40, 1 << 46);
    }));
}

/// What was read before the damage or the unknown is used.
#[test]
fn a_part_of_a_manifest_is_enough() {
    let manifest = written_manifest();
    let (start, _) = manifest.split_once(r#""findings""#).unwrap();
    let found = &find_file(NAME, &zip_with(start))[0];
    assert!(found.machine.is_some() && found.status.is_some());

    let newer = r#"{"format":"savekeeper-backup","schema_version":2,"status":"new","pc":"x"}"#;
    let found = &find_file(NAME, &zip_with(newer))[0];
    assert_eq!(found.finished_at.map(local), Some(NAME_DATE));
    assert_eq!((&found.machine, found.status), (&None, None));

    let unusual = manifest
        .replace("2026-09-28T14:41:57Z", "9999-12-31T23:59:59-23:59")
        .replace("DESKTOP-01", &"x".repeat(300));
    let found = &find_file(NAME, &zip_with(&unusual))[0];
    assert_eq!(found.finished_at.map(local), Some(NAME_DATE));
    assert!(found.machine.is_none() && found.status.is_some());
}

/// A real manifest is read only up to what is needed, a forged one up to the limit.
#[test]
fn only_a_bounded_part_of_a_manifest_is_read() {
    let watch = Arc::new(Watch::default());
    let read = |start: &str, endless: u8| {
        let mut count = 0;
        let mut manifest = Cursor::new(start.to_owned()).chain(std::io::repeat(endless));
        let mut manifest = CountingReader(&mut manifest, &mut count);
        let summary = crate::find::summary::read(&mut manifest, &watch);
        (summary, count)
    };
    let manifest = written_manifest();
    let (start, _) = manifest.split_once(r#""findings""#).unwrap();
    let (summary, count) = read(start, b'[');
    assert!(summary.unwrap().unwrap().machine.is_some());
    assert!(count <= 1 << 16, "{count}");
    for (start, endless) in [
        (r#"{"a":"#, b'['),
        (r#"{"format":""#, b'x'),
        (r#"{""#, b'x'),
        (r#"{"environment":{"machine_name":""#, b'x'),
        ("", b' '),
    ] {
        let (summary, count) = read(start, endless);
        assert!(summary.is_err(), "{start}");
        // serde_json tries to read once more after an error.
        assert!(count <= (8 << 20) + 10, "{start}: {count}");
    }
}

struct CountingReader<'a>(&'a mut dyn Read, &'a mut usize);

impl Read for CountingReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.0.read(buf)?;
        *self.1 += read;
        Ok(read)
    }
}

#[test]
fn reading_ends_at_the_limit_and_when_nobody_waits() {
    let watch = Arc::new(Watch::default());
    let read = |max_bytes| {
        let mut reader = Watched::new(io::repeat(0).take(100), &watch, max_bytes);
        reader.read_to_end(&mut Vec::new())
    };
    assert_eq!(read(100).unwrap(), 100);
    assert!(read(99).is_err());
    watch.stopped.store(true, Ordering::Relaxed);
    assert!(read(100).is_err());
}

#[test]
fn dates_are_read_from_names() {
    let date = |name| date_in(name).map(local);
    for name in [
        "savekeeper-pc-20261225-1420.zip.age",
        "savekeeper-pc-20261225-1420 (2).zip.age",
        "savekeeper-20200101-0000-20261225-1420 - copy.zip",
        "20261225-1420",
        "savekeeper-компьютер-20261225-1420.zip",
    ] {
        assert_eq!(date(name), Some(NAME_DATE), "{name}");
    }
    for name in [
        "",
        "mine.zip.age",
        "savekeeper-pc-20261325-1420.zip",
        "savekeeper-pc-20261225-2460.zip",
        "savekeeper-pc-120261225-1420.zip",
        "savekeeper-pc-20261225-14200.zip",
        "savekeeper-pc-20261225_1420.zip",
        "savekeeper-pc-+0261225-1420.zip",
        // `time` cannot move them to another time zone.
        "savekeeper-pc-99991231-2359.zip",
        "savekeeper-pc-00000101-0000.zip",
        "компьютерный",
    ] {
        assert_eq!(date(name), None, "{name}");
    }
}
