//! `cargo xtask bindings`: TypeScript types for the UI in `app/src/bindings.ts`
//! (SPEC-02 T-02-09, SPEC-12 §4.9).
//!
//! The types describe the JSON that Rust writes. The file is generated but committed: CI
//! generates it again and fails on a difference (SPEC-12 §4.8).
//!
//! Commands and events (SPEC-11 T-11-02) join here: a `tauri_specta::Builder` takes
//! [`core_types`] with `.types(..)` before its commands, so that these definitions are kept,
//! plus `.disable_serde_phases()` and `.dangerously_cast_bigints_to_number()`.

use std::fs;
use std::path::Path;

use anyhow::Context;
use specta::datatype::{DataType, Field, Fields, Primitive};
use specta::{Type, Types};
use specta_typescript::{Number, Typescript, Unknown};
use specta_util::Remapper;

/// The generated file, from the root of the workspace.
const FILE: &str = "app/src/bindings.ts";

const HEADER: &str = "// `cargo xtask bindings` writes this file (SPEC-02 T-02-09).";

pub fn run() -> anyhow::Result<()> {
    let path = workspace_root().join(FILE);
    fs::write(&path, render(&core_types())?).with_context(|| format!("cannot write {FILE}"))?;
    println!("{FILE}");
    Ok(())
}

fn workspace_root() -> &'static Path {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    xtask.parent().unwrap_or(xtask)
}

/// TypeScript declarations of `types`, sorted by name.
fn render(types: &Types) -> anyhow::Result<String> {
    // One shape per type instead of `X_Serialize` and `X_Deserialize`.
    let format = specta_serde::Format;
    Ok(Typescript::default().header(HEADER).export(types, format)?)
}

/// Every type of `sk-core` with a JSON form. Only the outer ones are listed, they bring the
/// types of their fields.
fn core_types() -> Types {
    let types = Types::default()
        .register::<sk_core::config::Config>()
        .register::<sk_core::env::Environment>()
        .register::<sk_core::events::Event>()
        .register::<sk_core::model::ScanReport>()
        .register::<sk_core::version::AppInfo>();
    as_written(json_types().remap_types(types))
}

/// How Rust types without an exact TypeScript equivalent are shown.
fn json_types() -> Remapper {
    fn definition<T: Type>() -> DataType {
        T::definition(&mut Types::default())
    }
    let number = definition::<Number>();
    Remapper::new()
        // Sizes and counters stay below 2^53 (SPEC-02 T-02-09); by default an error.
        .rule(Primitive::u64.into(), number.clone())
        .rule(Primitive::i64.into(), number.clone())
        // By default `number | null`, for NaN and infinity; our fractions are always finite.
        .rule(Primitive::f32.into(), number.clone())
        .rule(Primitive::f64.into(), number)
        // Any JSON. By default an error: specta does not unfold the recursive type.
        .rule(definition::<serde_json::Value>(), definition::<Unknown>())
}

/// Forgets `#[serde(default)]`: it lets a field be absent from what Rust reads, but Rust
/// always writes the field, so it must not be optional in TypeScript.
fn as_written(mut types: Types) -> Types {
    types.iter_mut(|named| match &mut named.ty {
        Some(DataType::Struct(item)) => {
            item.attributes.remove("serde:container:default");
            forget_defaults(&mut item.fields);
        }
        Some(DataType::Enum(item)) => {
            for (_, variant) in &mut item.variants {
                forget_defaults(&mut variant.fields);
            }
        }
        _ => {}
    });
    types
}

fn forget_defaults(fields: &mut Fields) {
    let forget = |field: &mut Field| {
        field.attributes.remove("serde:field:default");
    };
    match fields {
        Fields::Unit => {}
        Fields::Unnamed(fields) => fields.fields.iter_mut().for_each(forget),
        Fields::Named(fields) => fields.fields.iter_mut().for_each(|(_, f)| forget(f)),
    }
}

#[cfg(test)]
#[path = "bindings_tests.rs"]
mod tests;
