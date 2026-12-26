//! Checks what the end of a `zip` declares before the `zip` crate believes it: that crate
//! reserves memory for the declared number of files, and a failed allocation ends the
//! program (SPEC-13 §4.1).
//!
//! The record that is checked must be the one that the crate uses. The crate looks for it
//! backwards from the end of the file and goes on to earlier ones if something is wrong with
//! it. So the same first record is taken here, and only one with which the crate cannot go
//! on: every condition of the crate is met, and the directory ends right where the record
//! starts. All programs write archives like that.

use std::io::{self, Read, Seek, SeekFrom};

use crate::container::ReadError;

/// Signature of a record of the directory, and its shortest length.
const FILE: &[u8] = b"PK\x01\x02";
const FILE_BYTES: u64 = 46;
/// Signature of the record at the end, and its length without the comment.
const END: &[u8] = b"PK\x05\x06";
const END_BYTES: usize = 22;
/// The same for the ZIP64 record at the end. It could be longer, but nobody writes that, and
/// the crate would read the rest into memory.
const END64: &[u8] = b"PK\x06\x06";
const END64_BYTES: usize = 56;
/// The same for what leads from the first to the second.
const LOCATOR: &[u8] = b"PK\x06\x07";
const LOCATOR_BYTES: usize = 20;

/// The largest list of files to read into memory.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub files: u64,
    /// Length of the list in the archive.
    pub bytes: u64,
}

/// The list of files as the end of the archive declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Directory {
    files: u64,
    start: u64,
    bytes: u64,
    /// Start of the record that says this.
    end: u64,
}

/// Fails if the list of files in the archive is larger than `limits` or than what is really
/// there. After this the memory for it is limited, whatever the archive has.
pub(crate) fn check(source: &mut (impl Read + Seek), limits: Limits) -> Result<(), ReadError> {
    let directory = find(source)?.ok_or_else(|| damaged("no end of the archive"))?;
    if directory.start.checked_add(directory.bytes) != Some(directory.end)
        || directory.files > directory.bytes / FILE_BYTES
    {
        return Err(damaged("the end of the archive is wrong"));
    }
    if directory.files > limits.files || directory.bytes > limits.bytes {
        return Err(damaged("too many files in the archive"));
    }
    if directory.files > 0 && read_at::<4>(source, directory.start)? != *FILE {
        return Err(damaged("no list of files in the archive"));
    }
    Ok(())
}

fn damaged(reason: &str) -> ReadError {
    ReadError::Damaged(reason.to_owned())
}

/// Reads the last record at the end; `None` if there is none or it has unusual values.
fn find(source: &mut (impl Read + Seek)) -> io::Result<Option<Directory>> {
    let length = source.seek(SeekFrom::End(0))?;
    let most = END_BYTES as u64 + u64::from(u16::MAX);
    let tail_start = length.saturating_sub(most);
    source.seek(SeekFrom::Start(tail_start))?;
    let mut tail = Vec::new();
    source.by_ref().take(most).read_to_end(&mut tail)?;
    // Like the crate, take one whose comment ends before the file does.
    let last = (0..tail.len()).rev().find(|&at| {
        let record = &tail[at..];
        record.starts_with(END)
            && record.len() >= END_BYTES
            && record.len() >= END_BYTES + usize::from(u16_at(record, 20))
    });
    let Some(at) = last else { return Ok(None) };
    let (record, end) = (&tail[at..], tail_start + at as u64);
    let [files, bytes, start] = [
        u16_at(record, 10).into(),
        u32_at(record, 12),
        u32_at(record, 16),
    ];
    let is_large = files == u64::from(u16::MAX) || [bytes, start].contains(&u64::from(u32::MAX));
    if is_large {
        if let Some(locator) = end.checked_sub(LOCATOR_BYTES as u64) {
            let bytes: [u8; LOCATOR_BYTES] = read_at(source, locator)?;
            if bytes.starts_with(LOCATOR) {
                return find_large(source, locator, &bytes);
            }
        }
    }
    let is_one_disk = record[4..8] == [0; 4] && record[8..10] == record[10..12];
    Ok(is_one_disk.then_some(Directory {
        files,
        start,
        bytes,
        end,
    }))
}

/// Reads the ZIP64 record, which must be right before its `locator`.
fn find_large(
    source: &mut (impl Read + Seek),
    at: u64,
    locator: &[u8; LOCATOR_BYTES],
) -> io::Result<Option<Directory>> {
    let end = u64_at(locator, 8);
    if end.checked_add(END64_BYTES as u64) != Some(at) {
        return Ok(None);
    }
    let record: [u8; END64_BYTES] = read_at(source, end)?;
    let is_usual = record.starts_with(END64)
        && u64_at(&record, 4) == END64_BYTES as u64 - 12
        // One disk, in the locator (the number of disks may be 0) and in the record.
        && u32_at(locator, 4) == 0
        && u32_at(locator, 16) <= 1
        && record[16..24] == [0; 8]
        && record[24..32] == record[32..40];
    Ok(is_usual.then_some(Directory {
        files: u64_at(&record, 32),
        bytes: u64_at(&record, 40),
        start: u64_at(&record, 48),
        end,
    }))
}

fn read_at<const N: usize>(source: &mut (impl Read + Seek), at: u64) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    source.seek(SeekFrom::Start(at))?;
    source.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u64 {
    u64::from(u16_at(bytes, at)) | u64::from(u16_at(bytes, at + 2)) << 16
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u32_at(bytes, at) | u32_at(bytes, at + 4) << 32
}

#[cfg(test)]
pub(crate) mod tests;
