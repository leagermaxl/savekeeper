//! Tests of [`super`]. That the types fit the JSON of the `sk-core` snapshots is checked with
//! the TypeScript compiler in `app/src/bindings.test.ts`.

use std::path::PathBuf;

use super::*;

/// The contract of the `sk-core` types for the UI (SPEC-02 §8), without what other crates
/// add to the file.
#[test]
fn snapshot_core_types() {
    insta::assert_snapshot!("sk_core_types", render(&core_types()).unwrap());
}

#[test]
fn committed_file_is_current() {
    let committed = fs::read_to_string(workspace_root().join(FILE)).unwrap();
    assert!(
        committed == render(&core_types()).unwrap(),
        "{FILE} is out of date, run `cargo xtask bindings`"
    );
}

#[test]
fn output_is_the_same_every_time() {
    // Specta keeps the types in a `HashMap`, which has another order in every instance.
    let first = render(&core_types()).unwrap();
    assert_eq!(render(&core_types()).unwrap(), first);
    assert!(!first.contains('\r'));
}

#[test]
fn every_written_field_is_required() {
    assert!(!render(&core_types()).unwrap().contains("?: "));
}

/// Everything public in `sk-core` that serializes is exported.
#[test]
fn no_type_is_missing() {
    let ts = render(&core_types()).unwrap();
    let mut names = Vec::new();
    for file in rust_files(&workspace_root().join("crates/sk-core/src")) {
        names.extend(serializable_types(&fs::read_to_string(file).unwrap()));
    }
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

#[test]
fn finds_public_serializable_types() {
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
    assert_eq!(serializable_types(source), ["Plain", "Wrapped", "Tuple"]);
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
    files
}

/// Names of the `pub` types in `source` that derive `Serialize` or `Type`.
fn serializable_types(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for item in source.split("#[derive(").skip(1) {
        let Some((derives, rest)) = item.split_once(")]") else {
            continue;
        };
        let serializable = derives
            .split(',')
            .filter_map(|derive| derive.trim().rsplit("::").next())
            .any(|derive| derive == "Serialize" || derive == "Type");
        // The item comes after other attributes and comments.
        let declaration = rest.lines().map(str::trim_start).find(|line| {
            ["pub", "struct ", "enum "]
                .iter()
                .any(|start| line.starts_with(start))
        });
        let name = declaration.and_then(|line| {
            line.strip_prefix("pub struct ")
                .or_else(|| line.strip_prefix("pub enum "))
        });
        if let (true, Some(name)) = (serializable, name) {
            let end = name.find(|c: char| !c.is_alphanumeric());
            names.push(name[..end.unwrap_or(name.len())].to_owned());
        }
    }
    names
}
