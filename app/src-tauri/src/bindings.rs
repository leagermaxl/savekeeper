//! The generator of `app/src/bindings.ts`: types, commands and events for the UI
//! (SPEC-02 T-02-09, SPEC-11 T-11-02).
//!
//! It exists only in tests. `cargo xtask bindings` runs the test that writes the file, and
//! without it the same test fails when the committed file is out of date (SPEC-12 §4.8).
//!
//! The types describe the JSON that Rust writes, whichever crate they come from.

use std::path::Path;
use std::{fs, io};

use specta::datatype::{DataType, Field, Fields, Primitive};
use specta::{Type, Types};
use specta_typescript::{Error, Number, Typescript, Unknown};
use specta_util::Remapper;
use tauri::Runtime;
use tauri_specta::{Builder, BuilderConfiguration, ErrorHandlingMode, LanguageExt};

const HEADER: &str = "// `cargo xtask bindings` writes this file (SPEC-11 T-11-02).";

/// `app/src/bindings.ts` for the commands and events of `api` and the types of `sk-core`.
fn render<R: Runtime>(api: Builder<R>) -> Result<String, Error> {
    let mut api = configuration(&api.types(&core_types()));
    let json = json_types();
    api.types = as_written(json.remap_types(api.types));
    for command in &mut api.commands {
        let args = command.args.iter_mut().map(|(_, ty)| ty);
        for ty in args.chain(&mut command.result) {
            *ty = json.remap_dt(ty.clone());
        }
    }
    // One shape per type instead of `X_Serialize` and `X_Deserialize`.
    api.disable_serde_phases = true;
    // Promises reject like those of `invoke`: with a `CmdError`, or with the text of a refusal
    // by Tauri itself, which the other mode would pass off as a `CmdError`.
    api.error_handling = ErrorHandlingMode::Throw;

    // `tauri-specta` writes only to files.
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("bindings.ts");
    LanguageExt::export(Typescript::default().header(HEADER), &api, &file)?;
    Ok(fs::read_to_string(file)?)
}

/// The commands, events and types that `api` has collected: an exporter is the only one who
/// sees them.
fn configuration<R: Runtime>(api: &Builder<R>) -> BuilderConfiguration {
    struct Copy<'a>(&'a mut BuilderConfiguration);

    impl LanguageExt for Copy<'_> {
        type Error = io::Error;

        fn export(self, api: &BuilderConfiguration, _: &Path) -> io::Result<()> {
            *self.0 = api.clone();
            Ok(())
        }
    }

    let mut copy = BuilderConfiguration::default();
    match api.export(Copy(&mut copy), "") {
        Ok(()) => copy,
        Err(never) => unreachable!("{never}"),
    }
}

/// Names of the commands of `api`.
pub fn command_names<R: Runtime>(api: &Builder<R>) -> Vec<String> {
    let commands = configuration(api).commands;
    commands.iter().map(|it| it.name().to_owned()).collect()
}

/// Every type of `sk-core` with a JSON form. Only the outer ones are listed, they bring the
/// types of their fields.
fn core_types() -> Types {
    Types::default()
        .register::<sk_core::config::Config>()
        .register::<sk_core::env::Environment>()
        .register::<sk_core::events::Event>()
        .register::<sk_core::model::ScanReport>()
        .register::<sk_core::version::AppInfo>()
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
