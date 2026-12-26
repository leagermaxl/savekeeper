//! Tests of [`super`]. That the types fit the JSON of the `sk-core` snapshots is checked with
//! the TypeScript compiler in `app/src/bindings.test.ts`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use specta::datatype::{NamedReferenceType, Reference};
use specta_typescript::Exporter;
use tauri::test::MockRuntime;
use tauri_specta::{collect_commands, collect_events, Event};

use super::*;
use crate::error::CmdError;

/// The generated file, from the root of the workspace.
const FILE: &str = "app/src/bindings.ts";

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The whole file for the commands and events of the program.
fn bindings() -> String {
    render(crate::app::api::<MockRuntime>()).unwrap()
}

/// The part of `bindings` with the types, without the code around it.
fn types_of(bindings: &str) -> &str {
    let types = bindings.split_once("\n/* Types */").unwrap().1;
    types
        .split_once("\n/* Tauri Specta runtime */")
        .map_or(types, |(types, _)| types)
}

/// With `SK_UPDATE_BINDINGS=1` it writes the file: that is `cargo xtask bindings`, which finds
/// this test by its name.
#[test]
fn committed_file_is_current() {
    let path = workspace_root().join(FILE);
    let bindings = bindings();
    if std::env::var_os("SK_UPDATE_BINDINGS").is_some() {
        fs::write(path, bindings).unwrap();
        return;
    }
    assert!(
        fs::read_to_string(path).unwrap() == bindings,
        "{FILE} is out of date, run `cargo xtask bindings`"
    );
}

/// The contract of the `sk-core` types for the UI (SPEC-02 §8), without what this crate adds
/// to the file.
#[test]
fn snapshot_core_types() {
    let types = as_written(json_types().remap_types(core_types()));
    let ts = Exporter::from(Typescript::default()).export(&types, specta_serde::Format);
    insta::assert_snapshot!("sk_core_types", ts.unwrap());
}

#[test]
fn output_is_the_same_every_time() {
    // Specta keeps the types in a `HashMap`, which has another order in every instance.
    let first = bindings();
    assert_eq!(bindings(), first);
    assert!(!first.contains('\r'));
}

#[test]
fn every_written_field_is_required() {
    assert!(!types_of(&bindings()).contains("?: "));
}

/// Everything public in `sk-core` that serializes is exported.
#[test]
fn no_core_type_is_missing() {
    let ts = bindings();
    let names: Vec<_> = types_deriving(
        &workspace_root().join("crates/sk-core/src"),
        &["Serialize", "Type"],
    )
    .into_iter()
    .filter_map(|found| found.public.then_some(found.name))
    .collect();
    for known in ["Finding", "KnownFolder", "AppInfo"] {
        assert!(names.iter().any(|name| name == known), "{known} not found");
    }
    let missing: Vec<_> = names
        .iter()
        .filter(|name| !ts.contains(&format!("\nexport type {name} = ")))
        .collect();
    assert!(
        missing.is_empty(),
        "not in `core_types` (a type that is not for the UI should not be `pub`): {missing:?}"
    );
}

/// The UI takes everything a command rejects with for a `CmdError` (`app/src/api/errors.ts`),
/// but the generated wrapper does not name the type.
#[test]
fn every_command_fails_with_cmd_error() {
    let api = configuration(&crate::app::api::<MockRuntime>());
    for command in &api.commands {
        let error = match command.result() {
            Some(DataType::Reference(Reference::Named(result))) => match &result.inner {
                NamedReferenceType::Reference { generics, .. } => generics.get(1),
                _ => None,
            },
            _ => None,
        };
        let Some((_, DataType::Reference(Reference::Named(error)))) = error else {
            panic!("`{}` does not return a `Result`", command.name());
        };
        assert_eq!(api.types.get(error).unwrap().name, "CmdError");
    }
}

/// An event that `api` does not know panics when it is sent. A command that `api` does not
/// know is dead code for the compiler, so it needs no such test.
#[test]
fn every_event_is_in_the_api() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut written: Vec<_> = types_deriving(&src, &["Event"])
        .into_iter()
        .map(|found| found.name)
        .collect();
    written.sort();
    let api = configuration(&crate::app::api::<MockRuntime>());
    let mut known = Vec::new();
    for (name, (_, event)) in &api.events {
        // SPEC-11 §4.2; without `event_name` the name comes from the type.
        assert!(name.starts_with("sk://"), "{name}");
        let Reference::Named(event) = event else {
            panic!("{name} has no named type");
        };
        known.push(api.types.get(event).unwrap().name.to_string());
    }
    known.sort();
    assert_eq!(written, known);
}

// An API with everything that needs care. `Sample` is a type outside `sk-core`.

#[derive(Clone, Serialize, Deserialize, Type)]
struct Sample {
    #[serde(default)]
    note: String,
    size: u64,
    share: f64,
    raw: Vec<serde_json::Value>,
    links: BTreeMap<SampleLink, String>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
enum SampleLink {
    FirstPage,
}

#[derive(Clone, Serialize, Type, Event)]
#[tauri_specta(event_name = "sk://sample-done")]
struct SampleDone {
    sample: Sample,
}

#[tauri::command]
#[specta::specta]
async fn sample_command(
    sample: Sample,
    max_size: Option<u64>,
    share: f64,
) -> Result<Vec<f64>, CmdError> {
    let _ = (sample, max_size);
    Ok(vec![share])
}

fn sample_api() -> Builder<MockRuntime> {
    Builder::new()
        .commands(collect_commands![sample_command])
        .events(collect_events![SampleDone])
}

#[test]
fn commands_and_events_follow_the_rules_of_the_types() {
    let ts = render(sample_api()).unwrap();
    // The rest are the types of `sk-core` and the code of `tauri-specta`.
    let (api, _) = ts.split_once("\n/* Types */").unwrap();
    let mut shown = vec![api];
    for name in ["Sample", "SampleDone", "SampleLink", "CmdError"] {
        let types = types_of(&ts).split("\n\n");
        shown.extend(types.filter(|ty| ty.contains(&format!("export type {name} = "))));
    }
    insta::assert_snapshot!("sample_api", shown.join("\n\n"));
}

#[test]
fn events_reach_the_page_under_their_name() {
    use tauri::Listener;

    let app = tauri::test::mock_app();
    sample_api().mount_events(&app);
    let (tx, rx) = std::sync::mpsc::channel();
    app.listen_any("sk://sample-done", move |event| {
        tx.send(event.payload().to_owned()).unwrap();
    });
    let sample = Sample {
        note: String::new(),
        size: 1,
        share: 0.5,
        raw: vec![],
        links: BTreeMap::from([(SampleLink::FirstPage, "x".to_owned())]),
    };
    SampleDone { sample }.emit(&app).unwrap();
    let payload = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    assert_eq!(
        payload,
        r#"{"sample":{"note":"","size":1,"share":0.5,"raw":[],"links":{"first_page":"x"}}}"#
    );
}

#[test]
fn finds_types_by_derive() {
    let source = r#"
#[derive(Debug, Serialize, Type)]
/// A pub struct Comment
#[serde(rename_all = "snake_case")]
pub struct Plain {
}

#[derive(
    Debug, serde::Serialize,
)]
pub enum Wrapped {}

#[derive(specta::Type)]
pub struct Tuple(String);

#[derive(Serialize)]
pub(super) struct Message;
#[derive(Serialize)]
struct Private;
#[derive(Debug, Deserialize)]
pub struct ReadOnly;
"#;
    let found: Vec<_> = find_types(source, &["Serialize", "Type"])
        .into_iter()
        .map(|found| (found.name, found.public))
        .collect();
    assert_eq!(
        found,
        [
            ("Plain", true),
            ("Wrapped", true),
            ("Tuple", true),
            ("Message", false),
            ("Private", false)
        ]
        .map(|(name, public)| (name.to_owned(), public))
    );
}

/// A type found in the source code.
#[derive(Debug, PartialEq, Eq)]
struct Found {
    name: String,
    /// `pub` without a restriction like `pub(crate)`.
    public: bool,
}

/// Types in the files of `dir`, except in tests, that derive one of `traits`.
fn types_deriving(dir: &Path, traits: &[&str]) -> Vec<Found> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(types_deriving(&path, traits));
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && !path.to_string_lossy().ends_with("_tests.rs")
        {
            found.extend(find_types(&fs::read_to_string(path).unwrap(), traits));
        }
    }
    found
}

/// Types in `source` that derive one of `traits`.
fn find_types(source: &str, traits: &[&str]) -> Vec<Found> {
    let mut found = Vec::new();
    for item in source.split("#[derive(").skip(1) {
        let Some((derives, rest)) = item.split_once(")]") else {
            continue;
        };
        let wanted = derives
            .split(',')
            .filter_map(|derive| derive.trim().rsplit("::").next())
            .any(|derive| traits.contains(&derive));
        // The item comes after other attributes and comments.
        let declaration = rest.lines().map(str::trim_start).find(|line| {
            ["pub", "struct ", "enum "]
                .iter()
                .any(|start| line.starts_with(start))
        });
        let mut words = declaration.unwrap_or_default().split_whitespace();
        let public = declaration.is_some_and(|line| line.starts_with("pub "));
        let name = words
            .find(|word| ["struct", "enum"].contains(word))
            .and_then(|_| words.next());
        if let (true, Some(name)) = (wanted, name) {
            let end = name.find(|c: char| !c.is_alphanumeric());
            found.push(Found {
                name: name[..end.unwrap_or(name.len())].to_owned(),
                public,
            });
        }
    }
    found
}
