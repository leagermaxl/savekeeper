//! Kinds of the Journal (SPEC-11 §4.17), taken from the code of the application.

use std::fmt;

use serde::de::{Deserializer, Error, Visitor};
use serde::{forward_to_deserialize_any, Deserialize};
use sk_engine::journal::JournalKind;

/// The kind whose title is the text of the error; it has no hint (SPEC-11 §4.17).
pub const WITHOUT_TEXTS: &str = "action_failed";

/// Names of all kinds as in the i18n keys. serde knows them, so a new kind needs no change here.
pub fn all() -> &'static [&'static str] {
    match JournalKind::deserialize(Names) {
        Err(Variants(names)) => names,
        // `Names` never gives a value.
        Ok(_) => &[],
    }
}

/// A deserializer that fails with the names of the variants of an enum.
struct Names;

#[derive(Debug)]
struct Variants(&'static [&'static str]);

impl fmt::Display for Variants {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl std::error::Error for Variants {}

impl Error for Variants {
    fn custom<T: fmt::Display>(_: T) -> Self {
        Self(&[])
    }
}

impl<'de> Deserializer<'de> for Names {
    type Error = Variants;

    fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Variants> {
        Err(Variants(&[]))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        variants: &'static [&'static str],
        _: V,
    ) -> Result<V::Value, Variants> {
        Err(Variants(variants))
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option
        unit unit_struct newtype_struct seq tuple tuple_struct map struct identifier ignored_any
    }
}
