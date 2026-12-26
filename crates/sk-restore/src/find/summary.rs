//! Reads from `manifest.json` only what the list of backups shows. The manifest is untrusted
//! and large, so nothing else of it is kept, and the reading ends as soon as all is known:
//! SaveKeeper writes these fields before the lists of findings and files.

use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use serde::de::{DeserializeSeed, Error, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use sk_backup::{BackupManifest, BackupStatus};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::watch::{Watch, Watched};

/// How much of a manifest is read. Up to the end of `environment` a real one has a few KiB.
const MAX_BYTES: u64 = 8 << 20;
/// Longest name of a computer to show; those of Windows are shorter.
const MAX_MACHINE: usize = 255;
/// How far from the end of a manifest its `totals` are looked for.
const MAX_TAIL: u64 = 64 << 10;

/// What is known about a backup.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Summary {
    pub finished_at: Option<OffsetDateTime>,
    pub machine: Option<String>,
    pub status: Option<BackupStatus>,
}

/// Reads the summary from a manifest; `None` if it is not one of SaveKeeper. If only a part
/// of it is readable, the rest is unknown. Fails if it cannot be read or is no JSON up to
/// where that shows.
pub(super) fn read(manifest: &mut dyn Read, watch: &Arc<Watch>) -> io::Result<Option<Summary>> {
    let manifest = Watched::new(manifest, watch, MAX_BYTES);
    let manifest = BufReader::with_capacity(1 << 16, manifest);
    let mut fields = Fields::default();
    let end = fields.deserialize(&mut serde_json::Deserializer::from_reader(manifest));
    match end {
        _ if fields.is_ours => Ok(Some(Summary {
            finished_at: fields.finished_at.flatten(),
            machine: fields.machine.flatten(),
            status: fields.status.flatten(),
        })),
        // Of the other kind are values that a manifest does not have.
        Err(e) if !e.is_data() => Err(e.into()),
        _ => Ok(None),
    }
}

/// Keys of a manifest.
#[derive(Deserialize)]
#[serde(field_identifier, rename_all = "snake_case")]
enum Key {
    Format,
    Status,
    FinishedAt,
    Environment,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Environment {
    machine_name: String,
}

/// The fields that were read before the end or an error. Of a field, `Some(None)` is a value
/// that cannot be used.
#[derive(Default)]
struct Fields {
    is_ours: bool,
    finished_at: Option<Option<OffsetDateTime>>,
    machine: Option<Option<String>>,
    status: Option<Option<BackupStatus>>,
}

impl Fields {
    fn read<'de, A: MapAccess<'de>>(&mut self, key: &Key, map: &mut A) -> Result<(), A::Error> {
        match key {
            Key::Format => {
                self.is_ours = map.next_value::<String>()? == BackupManifest::FORMAT;
                if !self.is_ours {
                    return Err(A::Error::custom("another format"));
                }
            }
            Key::Status => {
                let status = map.next_value::<String>()?;
                self.status = Some(serde_json::from_value(status.into()).ok());
            }
            Key::FinishedAt => {
                let date = OffsetDateTime::parse(&map.next_value::<String>()?, &Rfc3339);
                self.finished_at = Some(date.ok().filter(|date| is_plausible(date.year())));
            }
            Key::Environment => {
                let machine = map.next_value::<Environment>()?.machine_name;
                let is_name = !machine.is_empty() && machine.chars().count() <= MAX_MACHINE;
                self.machine = Some(is_name.then_some(machine));
            }
            Key::Other => {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(())
    }

    fn is_complete(&self) -> bool {
        self.is_ours
            && self.finished_at.is_some()
            && self.machine.is_some()
            && self.status.is_some()
    }
}

impl<'de> DeserializeSeed<'de> for &mut Fields {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for &mut Fields {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a manifest")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
        while let Some(key) = map.next_key::<Key>()? {
            self.read(&key, &mut map)?;
            if self.is_complete() {
                // The only way to leave the rest unread.
                return Err(A::Error::custom("all is known"));
            }
        }
        Ok(())
    }
}

/// Whether a date with this year can be moved to any time zone: at the ends of what `time`
/// supports it would panic.
pub(super) fn is_plausible(year: i32) -> bool {
    (2000..=9998).contains(&year)
}

/// `totals.archive_bytes` of the manifest at `path`. It is written after the lists, so only
/// the end of the file is read; `None` if it is not there.
pub(super) fn archive_bytes(path: &Path, watch: &Watch) -> Option<u64> {
    #[derive(Deserialize)]
    struct Totals {
        archive_bytes: u64,
    }
    // Inside a string the quotes would be escaped.
    const KEY: &[u8] = br#""totals":"#;

    let mut file = File::open(path).ok()?;
    let length = file.seek(SeekFrom::End(0)).ok()?;
    file.seek(SeekFrom::Start(length.saturating_sub(MAX_TAIL)))
        .ok()?;
    let mut tail = Vec::new();
    file.take(MAX_TAIL).read_to_end(&mut tail).ok()?;
    watch.answered().ok()?;
    let at = tail.windows(KEY.len()).rposition(|bytes| bytes == KEY)?;
    let mut totals = serde_json::Deserializer::from_slice(&tail[at + KEY.len()..]).into_iter();
    let totals: Totals = totals.next()?.ok()?;
    Some(totals.archive_bytes)
}
