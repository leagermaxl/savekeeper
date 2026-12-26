//! Reads `manifest.json` of a backup and checks `format` and `schema_version`
//! (SPEC-13 FR-13-01, SPEC-10 §4.4).

use std::fmt;
use std::io::{BufReader, Read};

use serde::de::{DeserializeOwned, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use sk_backup::BackupManifest;

use crate::container::{Container, ReadError};

/// Path of the manifest in a backup.
pub(crate) const MANIFEST: &str = "manifest.json";
/// Largest manifest that is read; about 4 million files. A small archive could hold one
/// that takes all the memory.
const MAX_BYTES: u64 = 2 << 30;

/// The fields that tell what a manifest is, whatever else its version has.
#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    format: Scalar,
    #[serde(default)]
    schema_version: Scalar,
}

/// The value of a field of [`Head`]. It takes no memory, however large it is in the file.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Scalar {
    /// [`BackupManifest::FORMAT`].
    Format,
    Number(u64),
    /// Anything else, or no such field.
    #[default]
    Other,
}

impl<'de> Deserialize<'de> for Scalar {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct AnyValue;

        impl<'de> Visitor<'de> for AnyValue {
            type Value = Scalar;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("any value")
            }
            fn visit_str<E>(self, text: &str) -> Result<Scalar, E> {
                Ok(match text {
                    BackupManifest::FORMAT => Scalar::Format,
                    _ => Scalar::Other,
                })
            }
            fn visit_u64<E>(self, number: u64) -> Result<Scalar, E> {
                Ok(Scalar::Number(number))
            }
            fn visit_i64<E>(self, _: i64) -> Result<Scalar, E> {
                Ok(Scalar::Other)
            }
            fn visit_f64<E>(self, _: f64) -> Result<Scalar, E> {
                Ok(Scalar::Other)
            }
            fn visit_bool<E>(self, _: bool) -> Result<Scalar, E> {
                Ok(Scalar::Other)
            }
            fn visit_unit<E>(self) -> Result<Scalar, E> {
                Ok(Scalar::Other)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Scalar, A::Error> {
                while items.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Scalar::Other)
            }
            fn visit_map<A: MapAccess<'de>>(self, mut items: A) -> Result<Scalar, A::Error> {
                while items.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Scalar::Other)
            }
        }

        deserializer.deserialize_any(AnyValue)
    }
}

/// Why there is no usable manifest.
#[derive(Debug)]
pub(crate) enum ManifestError {
    /// It is no manifest of SaveKeeper, or there is none.
    Foreign,
    /// It has this newer version.
    Newer(u64),
    /// It cannot be read.
    Read(ReadError),
}

impl From<ReadError> for ManifestError {
    fn from(e: ReadError) -> Self {
        match e {
            ReadError::Missing => Self::Foreign,
            e => Self::Read(e),
        }
    }
}

/// Reads the manifest of the backup in `container`. The first pass only finds out what it
/// is: another JSON file or a newer version may have any other fields.
pub(crate) fn read(container: &Container) -> Result<BackupManifest, ManifestError> {
    check_head(container.read(MANIFEST, parse::<Head>)??)?;
    Ok(container.read(MANIFEST, parse::<BackupManifest>)??)
}

fn check_head(head: Head) -> Result<(), ManifestError> {
    if head.format != Scalar::Format {
        return Err(ManifestError::Foreign);
    }
    match head.schema_version {
        Scalar::Number(version) if version > BackupManifest::SCHEMA_VERSION.into() => {
            Err(ManifestError::Newer(version))
        }
        Scalar::Number(1..) => Ok(()),
        _ => Err(ReadError::Damaged("invalid schema_version".to_owned()).into()),
    }
}

fn parse<T: DeserializeOwned>(content: &mut dyn Read) -> Result<T, ReadError> {
    let content = BufReader::with_capacity(1 << 16, content.take(MAX_BYTES));
    serde_json::from_reader(content).map_err(|e| {
        if e.is_io() {
            ReadError::from(std::io::Error::from(e))
        } else {
            ReadError::Damaged(format!("{MANIFEST}: {e}"))
        }
    })
}
