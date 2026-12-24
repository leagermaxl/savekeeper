//! The end of a `zip` file, from the start of its directory on (SPEC-10 §4.3, T-10-11): a
//! hash of the bytes that were written, and one of what the records say. What is read
//! from the disk is compared with the bytes, so a flipped bit in any field is found, also
//! in those this program does not use.

use std::io::{self, BufReader, Read, Seek, SeekFrom};

use zip::read::{ArchiveOffset, Config};

/// Reads archives of our own: they start at the start of the file, nothing is guessed.
pub(crate) const CONFIG: Config = Config {
    archive_offset: ArchiveOffset::Known(0),
};

/// Signature of a directory record.
const RECORD: &[u8] = b"PK\x01\x02";
/// Length of a directory record without its name, extra field and comment.
const RECORD_BYTES: usize = 46;
/// Length of a local header without its name and extra field.
const LOCAL_BYTES: usize = 30;
/// Version a reader needs for zip64.
const ZIP64_VERSION: u16 = 45;
/// Id of the extra field with the values that do not fit into 32 bits.
const ZIP64_ID: u16 = 1;

/// What the end of an archive is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layout {
    /// Where the directory starts.
    start: u64,
    /// Bytes from there to the end of the file, and their hash.
    length: u64,
    bytes: blake3::Hash,
    /// Number of records, and a hash of what they say after `zip` writes them again.
    count: u64,
    records: blake3::Hash,
}

impl Layout {
    /// Whether the file in `reader` ends with exactly these bytes.
    pub fn matches(&self, reader: &mut (impl Read + Seek)) -> io::Result<bool> {
        reader.seek(SeekFrom::Start(self.start))?;
        let mut hasher = blake3::Hasher::new();
        // One byte more shows that the file is longer.
        let length = io::copy(&mut reader.take(self.length + 1), &mut hasher)?;
        Ok(length == self.length && hasher.finalize() == self.bytes)
    }

    /// Whether the first entries of the directory in `reader`, which was compared before,
    /// are those of `before`. The bytes may differ: when files are added, `zip` writes the
    /// sizes of every entry with zip64 fields as such fields.
    pub fn starts_with(&self, before: &Self, reader: &mut (impl Read + Seek)) -> io::Result<bool> {
        let mut hasher = blake3::Hasher::new();
        let mut valid = true;
        let read = self.each(before.count, reader, |record| {
            valid &= record.add_to(&mut hasher, record.versions).is_some();
        })?;
        Ok(valid && read == before.count && hasher.finalize() == before.records)
    }

    /// What the directory, which was compared before, says about the entries, in its order.
    pub fn common_fields(&self, reader: &mut (impl Read + Seek)) -> io::Result<Vec<CommonFields>> {
        let mut all = Vec::new();
        self.each(self.count, reader, |record| all.extend(record.common()))?;
        if all.len() as u64 != self.count {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(all)
    }

    /// Calls `found` with the first records, at most `count`; returns how many there are.
    fn each(
        &self,
        count: u64,
        reader: &mut (impl Read + Seek),
        mut found: impl FnMut(&Record<'_>),
    ) -> io::Result<u64> {
        reader.seek(SeekFrom::Start(self.start))?;
        let mut reader = BufReader::new(reader.take(self.length));
        let mut bytes = Vec::new();
        for read in 0..count {
            bytes.resize(RECORD_BYTES, 0);
            // The end of the archive may be shorter than a record.
            reader.read_exact(&mut bytes[..RECORD.len()])?;
            if !bytes.starts_with(RECORD) {
                return Ok(read);
            }
            reader.read_exact(&mut bytes[RECORD.len()..])?;
            bytes.resize(Record::length(&bytes), 0);
            reader.read_exact(&mut bytes[RECORD_BYTES..])?;
            found(&Record::new(&bytes));
        }
        Ok(count)
    }
}

/// The parts of a directory record.
struct Record<'a> {
    /// Of the program that made it, with the system in the high byte, and of a reader.
    versions: [u16; 2],
    /// Flags, method, time, date and CRC.
    same: [u8; 12],
    /// Compressed and real size, as they are in the record.
    sizes: [u32; 2],
    /// Disk number and attributes.
    attributes: &'a [u8],
    offset: u32,
    name: &'a [u8],
    extra: &'a [u8],
    comment: &'a [u8],
}

impl<'a> Record<'a> {
    /// The length of the record with a complete fixed part.
    fn length(header: &[u8]) -> usize {
        RECORD_BYTES
            + usize::from(u16_at(header, 28))
            + usize::from(u16_at(header, 30))
            + usize::from(u16_at(header, 32))
    }

    /// `bytes` has the length of the record.
    fn new(bytes: &'a [u8]) -> Self {
        let (name, rest) = bytes[RECORD_BYTES..].split_at(u16_at(bytes, 28).into());
        let (extra, comment) = rest.split_at(u16_at(bytes, 30).into());
        let mut same = [0; 12];
        same.copy_from_slice(&bytes[8..20]);
        Self {
            versions: [u16_at(bytes, 4), u16_at(bytes, 6)],
            same,
            sizes: [u32_at(bytes, 20), u32_at(bytes, 24)],
            attributes: &bytes[34..42],
            offset: u32_at(bytes, 42),
            name,
            extra,
            comment,
        }
    }

    /// `None` if the zip64 field is not one.
    fn common(&self) -> Option<CommonFields> {
        let (zip64, _) = split_extra(self.extra);
        let [compressed, real] = self.sizes;
        let [real, compressed, offset] = real_values([real, compressed, self.offset], zip64)?;
        Some(CommonFields {
            version: self.versions[1],
            same: self.same,
            sizes: [compressed, real],
            large_offset: offset >= u64::from(u32::MAX),
            offset,
        })
    }

    /// The versions in the record after `zip` has read it and written it again.
    fn versions_again(&self) -> [u16; 2] {
        let [made_by, needed] = self.versions;
        if split_extra(self.extra).0.is_none() {
            return self.versions;
        }
        let system = made_by & 0xff00;
        [
            system | (made_by & 0xff).max(ZIP64_VERSION),
            needed.max(ZIP64_VERSION),
        ]
    }

    /// Adds everything the record says, with these versions instead of its own; `None` as
    /// in [`common`](Self::common).
    fn add_to(&self, hasher: &mut blake3::Hasher, versions: [u16; 2]) -> Option<()> {
        let common = self.common()?;
        for number in versions {
            hasher.update(&number.to_le_bytes());
        }
        hasher.update(&common.same).update(self.attributes);
        for number in [common.sizes[0], common.sizes[1], common.offset] {
            hasher.update(&number.to_le_bytes());
        }
        let (_, others) = split_extra(self.extra);
        let lengths = [self.name.len(), others.len(), self.comment.len()];
        for length in lengths {
            hasher.update(&(length as u64).to_le_bytes());
        }
        hasher
            .update(self.name)
            .update(&others)
            .update(self.comment);
        Some(())
    }
}

/// What a directory record and the local header both say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CommonFields {
    version: u16,
    /// Flags, method, time, date and CRC, as they are in the file.
    same: [u8; 12],
    /// Compressed and real size.
    sizes: [u64; 2],
    /// Where the local header is, and whether that alone needs zip64.
    offset: u64,
    large_offset: bool,
}

/// Whether the local header at `start` says the same as the directory.
pub(crate) fn local_header_matches(
    reader: &mut (impl Read + Seek),
    start: u64,
    fields: &CommonFields,
    name: &[u8],
) -> io::Result<bool> {
    reader.seek(SeekFrom::Start(start))?;
    let mut header = [0; LOCAL_BYTES];
    reader.read_exact(&mut header)?;
    if !header.starts_with(b"PK\x03\x04") || usize::from(u16_at(&header, 26)) != name.len() {
        return Ok(false);
    }
    let mut rest = vec![0; name.len() + usize::from(u16_at(&header, 28))];
    reader.read_exact(&mut rest)?;
    let (local_name, extra) = rest.split_at(name.len());
    let (zip64, _) = split_extra(extra);
    let sizes = real_values([u32_at(&header, 22), u32_at(&header, 18)], zip64);
    // The header of a small file far behind has no zip64 fields. Its record gets them, and
    // with them another version, when files are added to the archive.
    let version = u16_at(&header, 4);
    let raised = fields.large_offset
        && fields.version == ZIP64_VERSION
        && zip64.is_none()
        && [10, 20].contains(&version);
    Ok((version == fields.version || raised)
        && header[6..18] == fields.same
        && sizes == Some([fields.sizes[1], fields.sizes[0]])
        && local_name == name)
}

/// The content of the zip64 field, and all other extra fields as they are.
fn split_extra(mut extra: &[u8]) -> (Option<&[u8]>, Vec<u8>) {
    let mut zip64 = None;
    let mut others = Vec::new();
    while extra.len() >= 4 {
        let end = 4 + usize::from(u16_at(extra, 2));
        let Some((field, rest)) = extra.split_at_checked(end) else {
            break;
        };
        if u16_at(field, 0) == ZIP64_ID && zip64.is_none() {
            zip64 = Some(&field[4..]);
        } else {
            others.extend_from_slice(field);
        }
        extra = rest;
    }
    others.extend_from_slice(extra);
    (zip64, others)
}

/// The values of `fields`: those that do not fit are in the zip64 field, one after
/// another. `None` if it has fewer or more of them.
fn real_values<const N: usize>(fields: [u32; N], zip64: Option<&[u8]>) -> Option<[u64; N]> {
    let mut zip64 = zip64.unwrap_or_default();
    let mut values = [0; N];
    for (value, field) in values.iter_mut().zip(fields) {
        *value = if field == u32::MAX {
            let (first, rest) = zip64.split_first_chunk()?;
            zip64 = rest;
            u64::from_le_bytes(*first)
        } else {
            field.into()
        };
    }
    zip64.is_empty().then_some(values)
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from(u16_at(bytes, at)) | u32::from(u16_at(bytes, at + 2)) << 16
}

/// Learns the [`Layout`] from the bytes of a directory while they are written.
#[derive(Debug, Default)]
pub(super) struct Tail {
    start: u64,
    length: u64,
    bytes: blake3::Hasher,
    count: u64,
    records: blake3::Hasher,
    /// The start of a record.
    pending: Vec<u8>,
    /// All records are written; what follows is the end of the archive.
    ended: bool,
}

impl Tail {
    /// Begins at `start`.
    pub fn at(start: u64) -> Self {
        Self {
            start,
            ..Self::default()
        }
    }

    /// Adds what is written next.
    pub fn write(&mut self, bytes: &[u8]) {
        self.bytes.update(bytes);
        self.length += bytes.len() as u64;
        if self.ended {
            return;
        }
        self.pending.extend_from_slice(bytes);
        while self.pending.len() >= RECORD.len() {
            if !self.pending.starts_with(RECORD) {
                self.ended = true;
                self.pending = Vec::new();
                return;
            }
            if self.pending.len() < RECORD_BYTES {
                return;
            }
            let length = Record::length(&self.pending);
            let Some(bytes) = self.pending.get(..length) else {
                return;
            };
            let record = Record::new(bytes);
            // One that is not valid never compares as equal: its count is missing.
            if record
                .add_to(&mut self.records, record.versions_again())
                .is_some()
            {
                self.count += 1;
            }
            self.pending.drain(..length);
        }
    }

    /// The layout, if a directory at `start` was the last thing written.
    pub fn layout(&self, start: u64) -> Option<Layout> {
        (self.ended && self.start == start).then(|| Layout {
            start,
            length: self.length,
            bytes: self.bytes.finalize(),
            count: self.count,
            records: self.records.finalize(),
        })
    }
}
