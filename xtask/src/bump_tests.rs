//! Tests of [`super`]; they work on copies in a temporary folder.

use super::*;

const MANIFEST: &str = r#"[workspace]
members = ["crates/*"]

[workspace.package]
# the version of everything
version = "0.1.0" # bumped by xtask
rust-version = "1.93"

[workspace.dependencies]
other = { version = "0.1.0" }

[package]
version = "0.1.0"
"#;

const LOCK: &str = r#"# generated
version = 4

[[package]]
name = "shake"
version = "0.1.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "00"

[[package]]
name = "sk-core"
version = "0.1.0"
dependencies = [
 "shake",
]

[[package]]
name = "vendored"
version = "3.0.0"
"#;

const PACKAGE: &str = r#"{
  "name": "savekeeper",
  "config": { "version": "0.1.0" },
  "version": "0.1.0",
  "private": true
}
"#;

fn version(text: &str) -> Version {
    parse_version(text).unwrap()
}

fn workspace(package: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("Cargo.toml"), MANIFEST).unwrap();
    fs::write(dir.path().join("Cargo.lock"), LOCK).unwrap();
    if let Some(text) = package {
        fs::create_dir(dir.path().join("app")).unwrap();
        fs::write(dir.path().join("app/package.json"), text).unwrap();
    }
    dir
}

#[test]
fn only_the_project_version_changes() {
    let dir = workspace(Some(PACKAGE));
    let old = bump(dir.path(), &version("0.2.0-beta.1")).unwrap();
    assert_eq!(old, "0.1.0");

    let text = |name: &str| read(&dir.path().join(name)).unwrap();
    assert_eq!(
        text("Cargo.toml"),
        MANIFEST.replace(
            "version = \"0.1.0\" # bumped",
            "version = \"0.2.0-beta.1\" # bumped"
        )
    );
    assert_eq!(
        text("Cargo.lock"),
        LOCK.replace(
            "\"sk-core\"\nversion = \"0.1.0\"",
            "\"sk-core\"\nversion = \"0.2.0-beta.1\""
        )
    );
    assert_eq!(
        text("app/package.json"),
        PACKAGE.replace(
            "  \"version\": \"0.1.0\",",
            "  \"version\": \"0.2.0-beta.1\","
        )
    );
}

#[test]
fn a_different_package_version_is_brought_in_line() {
    let dir = workspace(Some(r#"{"version":"0.0.0"}"#));
    bump(dir.path(), &version("0.1.0")).unwrap();
    let package = read(&dir.path().join("app/package.json")).unwrap();
    assert_eq!(package, r#"{"version":"0.1.0"}"#);
    assert_eq!(read(&dir.path().join("Cargo.toml")).unwrap(), MANIFEST);
}

#[test]
fn works_without_the_frontend() {
    let dir = workspace(None);
    bump(dir.path(), &version("1.0.0")).unwrap();
    assert!(!dir.path().join("app").exists());
}

#[test]
fn nothing_is_written_on_an_error() {
    let dir = workspace(Some(r#"{"name": "savekeeper"}"#));
    let error = bump(dir.path(), &version("0.2.0")).unwrap_err();
    assert!(format!("{error:#}").contains("version"), "{error:#}");
    assert_eq!(read(&dir.path().join("Cargo.toml")).unwrap(), MANIFEST);
    assert_eq!(read(&dir.path().join("Cargo.lock")).unwrap(), LOCK);

    fs::write(dir.path().join("Cargo.toml"), "[workspace]\n").unwrap();
    assert!(bump(dir.path(), &version("0.2.0")).is_err());
}

#[test]
fn versions_are_strict_semver() {
    for bad in ["", "1", "0.2", "v0.2.0", "0.2.0+abc", "01.0.0"] {
        assert!(parse_version(bad).is_err(), "{bad}");
    }
}

/// Copies of the real files: every workspace crate gets the new version, and no other package
/// does (`bump_lock` relies on the format cargo writes).
#[test]
fn real_manifests_are_understood() {
    let xtask = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = xtask.parent().unwrap();
    let dir = tempfile::tempdir().unwrap();
    for name in ["Cargo.toml", "Cargo.lock"] {
        fs::write(dir.path().join(name), read(&root.join(name)).unwrap()).unwrap();
    }
    let old = bump(dir.path(), &version("98.7.6")).unwrap();
    assert_eq!(old, env!("CARGO_PKG_VERSION"));

    let lock = read(&dir.path().join("Cargo.lock")).unwrap();
    for block in lock.split("[[package]]").skip(1) {
        let local = !block.contains("\nsource = ");
        assert_eq!(local, block.contains("version = \"98.7.6\""), "{block}");
    }
    assert!(lock.contains("name = \"xtask\"\nversion = \"98.7.6\""));
}
