//! Tests of `pack` on a small copy of the repository layout.

use std::io::Read;
use std::sync::LazyLock;

use sk_core::config::Config;
use sk_games::{ManifestSource, ManifestStore};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;
use zip::ZipArchive;

use super::*;

const NAME: &str = "SaveKeeper-0.1.0-windows-x86_64";

fn commit(digit: char) -> Sources {
    Sources::Commit {
        hash: digit.to_string().repeat(40),
        modified: false,
    }
}

/// Options of a release of the commit that `repository` is built from.
fn complete() -> Options<'static> {
    static SOURCES: LazyLock<Sources> = LazyLock::new(|| commit('a'));
    Options {
        name: NAME,
        sources: &SOURCES,
        bundle_manifest: false,
        incomplete: false,
    }
}

/// Everything a release needs.
fn repository() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in [
        ("LICENSE", "MIT"),
        ("xtask/templates/README.txt", "\u{feff}Привет\r\n"),
        ("third_party/ludusavi/manifest.yaml", "Some Game: {}\n"),
        ("third_party/ludusavi/manifest.date", "2026-10-03\n"),
        ("dist/THIRD_PARTY_LICENSES.html", ""),
        (&format!("dist/{NAME}/savekeeper.exe"), "gui"),
        (&format!("dist/{NAME}/savekeeper-cli.exe"), "cli"),
    ] {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let page = licenses::tests::sample_page(dir.path());
    fs::write(dir.path().join("dist").join(LICENSES), page).unwrap();
    let sources = commit('a');
    marker::finish(&dir.path().join("dist"), NAME, &sources, &sources).unwrap();
    dir
}

fn without_licenses() -> TempDir {
    let dir = repository();
    fs::remove_file(dir.path().join("dist").join(LICENSES)).unwrap();
    dir
}

fn open(path: &Path) -> ZipArchive<File> {
    ZipArchive::new(File::open(path).unwrap()).unwrap()
}

fn names(path: &Path) -> Vec<String> {
    let zip = open(path);
    let names = zip.file_names().map(|name| name.unwrap().into_owned());
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

fn zips(root: &Path) -> Vec<String> {
    fs::read_dir(root.join("dist"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains(".zip"))
        .collect()
}

#[test]
fn the_zip_has_exactly_the_files_of_the_release() {
    let dir = repository();
    // Left by a program that was started in the folder.
    let folder = dir.path().join("dist").join(NAME);
    fs::create_dir_all(folder.join("savekeeper-data/scans")).unwrap();
    fs::write(folder.join("savekeeper-data/scans/1.json"), "private").unwrap();
    fs::write(folder.join("savekeeper.config.json"), "{}").unwrap();

    let packed = pack(dir.path(), &complete()).unwrap();
    assert_eq!(
        packed.zip.file_name().unwrap(),
        format!("{NAME}.zip").as_str()
    );
    assert_eq!(zips(dir.path()), [format!("{NAME}.zip")]);
    assert_eq!(
        names(&packed.zip),
        [
            "LICENSE",
            "README.txt",
            "THIRD_PARTY_LICENSES.html",
            "savekeeper-cli.exe",
            "savekeeper.exe"
        ]
    );
    let mut readme = String::new();
    let mut zip = open(&packed.zip);
    let mut entry = zip.by_name("README.txt").unwrap();
    entry.read_to_string(&mut readme).unwrap();
    assert_eq!(readme, "\u{feff}Привет\r\n");
}

#[test]
fn packing_again_replaces_the_zip() {
    let dir = repository();
    pack(dir.path(), &complete()).unwrap();
    fs::write(dir.path().join("LICENSE"), "MIT, new").unwrap();
    let packed = pack(dir.path(), &complete()).unwrap();
    let mut text = String::new();
    let mut zip = open(&packed.zip);
    zip.by_name("LICENSE")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, "MIT, new");
}

#[test]
fn a_missing_file_leaves_no_zip() {
    let dir = without_licenses();
    fs::remove_file(dir.path().join("LICENSE")).unwrap();
    let error = pack(dir.path(), &complete()).unwrap_err().to_string();
    assert!(error.contains(LICENSES), "{error}");
    assert!(error.contains("LICENSE,"), "{error}");
    assert!(zips(dir.path()).is_empty());
}

#[test]
fn an_empty_file_leaves_no_zip() {
    for name in ["LICENSE", "dist/THIRD_PARTY_LICENSES.html"] {
        let dir = repository();
        fs::write(dir.path().join(name), "").unwrap();
        let error = pack(dir.path(), &complete()).unwrap_err().to_string();
        assert!(error.contains("Missing or empty"), "{error}");
        assert!(zips(dir.path()).is_empty());
    }
}

#[test]
fn a_page_without_the_credit_of_the_game_data_is_not_packed() {
    let dir = repository();
    let path = dir.path().join("dist").join(LICENSES);
    let html = fs::read_to_string(&path).unwrap();
    for bad in [
        html.replace("PCGamingWiki", ""),
        html[..html.len() / 2].to_owned(),
    ] {
        fs::write(&path, bad).unwrap();
        for incomplete in [false, true] {
            let options = Options {
                incomplete,
                ..complete()
            };
            let error = pack(dir.path(), &options).unwrap_err().to_string();
            assert!(error.contains("cargo xtask licenses"), "{error}");
        }
    }
    assert!(zips(dir.path()).is_empty());
}

#[test]
fn an_outdated_page_is_not_packed() {
    let dir = repository();
    fs::write(dir.path().join("Cargo.lock"), "new").unwrap();
    for incomplete in [false, true] {
        let options = Options {
            incomplete,
            ..complete()
        };
        let error = format!("{:#}", pack(dir.path(), &options).unwrap_err());
        assert!(error.contains("the page is outdated"), "{error}");
    }
    assert!(zips(dir.path()).is_empty());
    // Without a page there is nothing to compare.
    fs::remove_file(dir.path().join("dist").join(LICENSES)).unwrap();
    let options = Options {
        incomplete: true,
        ..complete()
    };
    pack(dir.path(), &options).unwrap();
}

#[test]
fn programs_without_a_good_build_are_not_packed() {
    let dir = repository();
    let dist = dir.path().join("dist");
    for incomplete in [false, true] {
        let options = Options {
            sources: &commit('b'),
            incomplete,
            ..complete()
        };
        pack(dir.path(), &options).unwrap_err();
    }
    marker::start(&dist, NAME).unwrap();
    pack(dir.path(), &complete()).unwrap_err();
    fs::remove_file(dist.join(format!("{NAME}.build"))).unwrap();
    pack(dir.path(), &complete()).unwrap_err();
    assert!(zips(dir.path()).is_empty());
}

#[test]
fn a_test_zip_is_marked_even_with_all_files() {
    let dir = repository();
    let options = Options {
        incomplete: true,
        ..complete()
    };
    let packed = pack(dir.path(), &options).unwrap();
    assert_eq!(zips(dir.path()), [format!("{NAME}-incomplete.zip")]);
    assert_eq!(names(&packed.zip).len(), 5);
}

#[test]
fn a_zip_without_licenses_is_marked() {
    let dir = without_licenses();
    let options = Options {
        incomplete: true,
        ..complete()
    };
    let packed = pack(dir.path(), &options).unwrap();
    assert_eq!(zips(dir.path()), [format!("{NAME}-incomplete.zip")]);
    assert_eq!(names(&packed.zip).len(), 4);
    // Only the licenses may be missing.
    fs::remove_file(dir.path().join("LICENSE")).unwrap();
    pack(dir.path(), &options).unwrap_err();
}

#[test]
fn a_program_that_grew_over_the_limit_is_not_packed() {
    let dir = repository();
    let gui = dir.path().join("dist").join(NAME).join(GUI_EXE);
    let file = File::options().write(true).open(gui).unwrap();
    file.set_len(super::super::MAX_GUI_SIZE + 1).unwrap();
    pack(dir.path(), &complete()).unwrap_err();
    assert!(zips(dir.path()).is_empty());
}

#[tokio::test]
async fn the_program_finds_the_bundled_manifest() {
    let dir = repository();
    let options = Options {
        bundle_manifest: true,
        ..complete()
    };
    let packed = pack(dir.path(), &options).unwrap();
    let mut zip = open(&packed.zip);
    let modified = zip.by_name(MANIFEST).unwrap().last_modified().unwrap();
    assert_eq!(
        (modified.year(), modified.month(), modified.day()),
        (2026, 10, 3)
    );

    let unpacked = dir.path().join("unpacked");
    zip.extract(&unpacked).unwrap();
    let store = ManifestStore::new(&Config::default(), &unpacked.join("savekeeper-data"));
    let manifest = store.load(false, &CancellationToken::new()).await.unwrap();
    assert_eq!(manifest.meta.source, ManifestSource::Cache);
    assert!(manifest.games.contains_key("Some Game"));
}

#[test]
fn a_wrong_snapshot_date_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manifest.date");
    for text in ["", "2026-10", "2026-13-01", "2026-02-30", "03.10.2026"] {
        fs::write(&path, text).unwrap();
        snapshot_date(&path).unwrap_err();
    }
}
