use tempfile::TempDir;

use super::*;

const MIT: &str = "MIT License\n\nCopyright (c) A\n\nPermission is hereby granted, free of\ncharge, to any person";
const ISC: &str = "Permission to use, copy, modify, and/or distribute this software for any";

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// `package.json` with `more` fields and a license file.
fn package(root: &Path, folder: &str, license: &str, more: &str, text: &str) {
    let name = folder.rsplit_once("node_modules/").unwrap().1;
    let manifest =
        format!(r#"{{"name": "{name}", "version": "1.0.0", "license": "{license}"{more}}}"#);
    write(root, &format!("{folder}/package.json"), &manifest);
    write(root, &format!("{folder}/LICENSE"), text);
}

/// An app with two packages of its own, one below them, a tool, and the two build tools.
fn app() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "package.json",
        r#"{"name": "app", "version": "0.1.0", "dependencies": {"@s/a": "^1", "b": "^1"},
            "devDependencies": {"eslint": "^1"}}"#,
    );
    write(
        root,
        "pnpm-lock.yaml",
        "packages:\n  '@s/a@1.0.0':\n  b@1.0.0:\n  tslib@1.0.0:\n  tailwindcss@1.0.0:\n  vite@1.0.0:\n",
    );
    let more = r#", "author": {"name": "Ann"}, "dependencies": {"tslib": "^1", "b": "*"},
        "optionalDependencies": {"only-on-mac": "1"},
        "peerDependencies": {"b": "*", "typescript": "*"},
        "peerDependenciesMeta": {"typescript": {"optional": true}}"#;
    package(root, "node_modules/@s/a", "Apache-2.0 OR MIT", more, MIT);
    package(
        root,
        "node_modules/@s/a/node_modules/tslib",
        "0BSD",
        "",
        ISC,
    );
    let circle = r#", "author": "Bob", "dependencies": {"@s/a": "*"}"#;
    package(root, "node_modules/b", "ISC", circle, ISC);
    package(root, "node_modules/eslint", "GPL-3.0", "", "");
    package(
        root,
        "node_modules/tailwindcss",
        "MIT",
        r#", "dependencies": {"x": "1"}"#,
        MIT,
    );
    let vite = format!("{MIT}\n# Licenses of bundled dependencies\nBlueOak");
    package(root, "node_modules/vite", "MIT", "", &vite);
    dir
}

fn problems(dir: &TempDir) -> Vec<String> {
    let mut problems = Vec::new();
    collect(dir.path(), &mut problems).unwrap();
    problems
}

/// The only problem.
fn problem(dir: &TempDir) -> String {
    let mut problems = problems(dir);
    assert_eq!(problems.len(), 1, "{problems:?}");
    problems.remove(0)
}

#[test]
fn packages_of_the_page_are_found_without_tools() {
    let dir = app();
    let mut problems = Vec::new();
    let found = collect(dir.path(), &mut problems).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    let names: Vec<_> = found.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["@s/a", "b", "tailwindcss", "tslib", "vite"]);
    assert_eq!(found[0].authors, ["Ann"]);
    assert_eq!(found[1].authors, ["Bob"]);
    assert_eq!(found[0].url, "https://www.npmjs.com/package/@s/a/v/1.0.0");
    assert_eq!(found[0].texts[0].title, "LICENSE");
    // Without the libraries of the build tool.
    assert_eq!(found[4].texts[0].body, MIT);
}

#[test]
fn a_license_that_is_not_allowed_is_a_problem() {
    let dir = app();
    package(dir.path(), "node_modules/b", "GPL-3.0", "", ISC);
    assert!(problem(&dir).contains("npm b@1.0.0: the license `GPL-3.0` is not on the allow-list"));
    // Only tslib may have 0BSD.
    package(dir.path(), "node_modules/b", "0BSD", "", ISC);
    assert!(problem(&dir).contains("`0BSD` is not on the allow-list"));
    let manifest = r#"{"name": "b", "version": "1.0.0"}"#;
    write(dir.path(), "node_modules/b/package.json", manifest);
    assert!(problem(&dir).contains("no license in package.json"));
}

#[test]
fn a_missing_text_is_a_problem() {
    let dir = app();
    let file = dir.path().join("node_modules/b/LICENSE");
    for text in ["", "See https://example.com", MIT] {
        fs::write(&file, text).unwrap();
        assert!(problem(&dir).contains("npm b@1.0.0: no text of the license `ISC`"));
    }
    fs::remove_file(file).unwrap();
    assert!(problem(&dir).contains("no text of the license `ISC`"));
}

#[test]
fn the_text_of_vite_must_have_the_known_heading() {
    let dir = app();
    write(dir.path(), "node_modules/vite/LICENSE", MIT);
    assert!(problem(&dir).contains("npm vite@1.0.0: LICENSE has no line"));
}

#[test]
fn node_modules_must_fit_the_lock_file() {
    let dir = app();
    write(dir.path(), "pnpm-lock.yaml", "  bb@1.0.0:\n  b@1.0.0-rc:\n");
    let problems = problems(&dir);
    assert_eq!(problems.len(), 5, "{problems:?}");
    assert!(problems
        .iter()
        .any(|p| p.starts_with("npm b@1.0.0 is not in pnpm-lock.yaml")));
}

#[test]
fn a_missing_package_is_a_problem() {
    let dir = app();
    package(
        dir.path(),
        "node_modules/b",
        "ISC",
        r#", "dependencies": {"gone": "1"}"#,
        ISC,
    );
    assert!(problem(&dir).contains("npm gone, a dependency of b@1.0.0"));
    package(
        dir.path(),
        "node_modules/b",
        "ISC",
        r#", "peerDependencies": {"gone": "1"}"#,
        ISC,
    );
    assert!(problem(&dir).contains("npm b@1.0.0 needs gone"));
    let json = r#"{"name": "app", "version": "0.1.0", "dependencies": {"gone": "1"}}"#;
    write(dir.path(), "package.json", json);
    collect(dir.path(), &mut Vec::new()).unwrap_err();
}
