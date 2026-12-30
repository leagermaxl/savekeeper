use serde_json::{json, Value};
use tempfile::TempDir;

use std::fs;

use super::*;

const STANDARD_MIT: &str = "MIT License\n\nCopyright (c) <year> <copyright holders>";

/// Crates in a folder and the JSON of cargo-about about them.
struct Sample {
    dir: TempDir,
    crates: Vec<Value>,
    licenses: Vec<Value>,
}

impl Sample {
    fn new() -> Sample {
        Sample {
            dir: tempfile::tempdir().unwrap(),
            crates: Vec::new(),
            licenses: Vec::new(),
        }
    }

    /// `texts` are those that cargo-about reports, `files` those of the package.
    fn add(&mut self, name: &str, license: &str, texts: &[(&str, &str)], files: &[(&str, &str)]) {
        let root = self.dir.path().join(name);
        fs::create_dir_all(&root).unwrap();
        for (path, text) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let package = json!({
            "name": name, "version": "1.0.0", "authors": ["Ann"], "repository": "https://x/repo",
            "manifest_path": root.join("Cargo.toml"), "edition": "2021",
        });
        self.crates
            .push(json!({ "package": package, "license": license }));
        for (id, text) in texts {
            let used_by = [json!({ "crate": package, "path": null })];
            self.licenses
                .push(json!({ "id": id, "text": text, "used_by": used_by }));
        }
    }

    fn about(&self) -> About {
        serde_json::from_value(json!({
            "overview": [], "licenses": self.licenses, "crates": self.crates,
        }))
        .unwrap()
    }

    fn collect(&self, without: &[(&str, Instead)]) -> (Vec<Component>, Vec<String>) {
        let names = self
            .crates
            .iter()
            .map(|c| c["package"]["name"].as_str().unwrap());
        let inside = names
            .map(|name| (name.to_owned(), "1.0.0".to_owned()))
            .collect();
        let mut problems = Vec::new();
        // Both programs have the same crates.
        let abouts = vec![self.about(), self.about()];
        let found = components(
            self.dir.path(),
            &inside,
            abouts,
            without,
            &[],
            &mut problems,
        )
        .unwrap();
        (found, problems)
    }
}

#[test]
fn the_tree_gives_crates_outside_the_workspace() {
    let tree = "\
savekeeper-app v0.1.0 (/my files/ws/app/src-tauri)
serde v1.0.229
zstd-sys v2.1.0+zstd.1.5.7

sk-cli v0.1.0 (/my files/ws/crates/sk-cli) (*)
serde v1.0.229 (*)
fork v1.0.0 (https://example.com/fork?rev=1#abc)
near v1.0.0 (/my files/ws-other/near)
";
    let of = |tree| crates_of(tree, Path::new("/my files/ws"));
    let crates = of(tree).unwrap();
    let crates: Vec<_> = crates.iter().map(|(n, v)| format!("{n} {v}")).collect();
    assert_eq!(
        crates,
        [
            "fork 1.0.0",
            "near 1.0.0",
            "serde 1.0.229",
            "zstd-sys 2.1.0+zstd.1.5.7"
        ]
    );
    for bad in ["", "error", "serde 1.0"] {
        of(bad).unwrap_err();
    }
}

#[test]
fn a_crate_gets_its_texts_and_notices() {
    let mut sample = Sample::new();
    sample.add(
        "a",
        "MIT OR Apache-2.0",
        &[("MIT", "\r\nCopyright Ann\r\nMIT \r\n")],
        &[
            ("LICENSE-MIT", "Copyright Ann\nMIT\n"),
            ("LICENSE-APACHE", "apache"),
            ("COPYRIGHT", "notice"),
            ("src/other/LICENSE", "other"),
            ("src/license.rs", "code"),
            ("src/LicenseProtection/mod.rs", "code"),
            ("src/main.rs", "code"),
        ],
    );
    let (found, problems) = sample.collect(&[]);
    assert!(problems.is_empty(), "{problems:?}");
    let texts: Vec<_> = found[0]
        .texts
        .iter()
        .map(|t| (&*t.title, &*t.body))
        .collect();
    assert_eq!(
        texts,
        [
            ("MIT", "Copyright Ann\nMIT"),
            ("COPYRIGHT of a", "notice"),
            ("src/other/LICENSE of a", "other")
        ]
    );
    assert_eq!(found[0].authors, ["Ann"]);
    assert_eq!(found[0].url, "https://crates.io/crates/a/1.0.0");
    assert!(found[0].notes.is_empty());
}

/// cargo-about silently takes the standard text for a crate without a file.
#[test]
fn a_crate_without_a_text_is_a_problem() {
    let mut sample = Sample::new();
    sample.add(
        "good",
        "MIT",
        &[("MIT", STANDARD_MIT)],
        &[("LICENSE", STANDARD_MIT)],
    );
    sample.add(
        "bad",
        "MIT",
        &[("MIT", STANDARD_MIT)],
        &[("README.md", "MIT")],
    );
    sample.add("none", "MIT", &[], &[("LICENSE", "x")]);
    let (_, problems) = sample.collect(&[]);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].starts_with("crate bad 1.0.0: no text of MIT"));
    assert!(problems[1].starts_with("crate none 1.0.0: cargo-about found no license"));
}

#[test]
fn a_crate_unknown_to_cargo_about_is_a_problem() {
    let inside = BTreeSet::from([("new".to_owned(), "2.0.0".to_owned())]);
    let mut problems = Vec::new();
    let sample = Sample::new();
    components(
        sample.dir.path(),
        &inside,
        vec![sample.about()],
        &[],
        &[],
        &mut problems,
    )
    .unwrap();
    assert_eq!(
        problems,
        ["crate new 2.0.0 is not in the output of cargo-about"]
    );
}

#[test]
fn a_license_that_is_not_allowed_is_a_problem() {
    let mut sample = Sample::new();
    sample.add("a", "GPL-3.0", &[("GPL-3.0", "gpl")], &[("LICENSE", "gpl")]);
    let (_, problems) = sample.collect(&[]);
    assert_eq!(
        problems,
        ["crate a 1.0.0: GPL-3.0 is not on the allow-list"]
    );
}

#[test]
fn listed_crates_get_another_text_and_a_note() {
    let mut sample = Sample::new();
    let mit = [("MIT", STANDARD_MIT)];
    sample.add(
        "apache",
        "Apache-2.0",
        &[("Apache-2.0", "apache")],
        &[("LICENSE", "apache")],
    );
    sample.add("dual", "MIT OR Apache-2.0", &mit, &[]);
    sample.add("mit", "MIT", &mit, &[]);
    sample.add("part", "MIT", &mit, &[]);
    sample.add(
        "whole",
        "MIT",
        &[("MIT", "Copyright Bob")],
        &[("LICENSE", "Copyright Bob")],
    );
    let (found, problems) = sample.collect(&[
        ("dual", Instead::Apache),
        ("mit", Instead::Standard),
        ("part", Instead::SameRepository("whole")),
    ]);
    assert!(problems.is_empty(), "{problems:?}");
    let texts: Vec<_> = found
        .iter()
        .map(|c| (&*c.texts[0].title, &*c.texts[0].body))
        .collect();
    assert_eq!(
        texts,
        [
            ("Apache-2.0", "apache"),
            ("Apache-2.0", "apache"),
            ("MIT, standard text", STANDARD_MIT),
            ("MIT", "Copyright Bob"),
            ("MIT", "Copyright Bob"),
        ]
    );
    let notes: Vec<_> = found.iter().map(|c| !c.notes.is_empty()).collect();
    assert_eq!(notes, [false, true, true, true, false]);
}

#[test]
fn a_wrong_or_old_entry_of_the_list_is_a_problem() {
    let mut sample = Sample::new();
    let mit = [("MIT", STANDARD_MIT)];
    sample.add("mit", "MIT", &mit, &[]);
    sample.add("part", "MIT", &mit, &[]);
    sample.add(
        "fixed",
        "MIT",
        &[("MIT", "Copyright Bob")],
        &[("LICENSE", "Copyright Bob")],
    );
    let (_, problems) = sample.collect(&[
        ("fixed", Instead::Standard),
        ("mit", Instead::Apache),
        ("part", Instead::SameRepository("mit")),
    ]);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].contains("`MIT` does not offer Apache-2.0"));
    assert!(problems[1].contains("mit of the same repository has no text"));
    assert!(problems[2].starts_with("crate fixed is in WITHOUT_TEXT"));
}

#[test]
fn a_listed_crate_with_a_new_license_file_is_a_problem() {
    let mut sample = Sample::new();
    let (mit, files) = (
        [("MIT", STANDARD_MIT)],
        [("docs/LICENSE_NEW", "Copyright Ann")],
    );
    sample.add("mit", "MIT", &mit, &files);
    sample.add("part", "MIT", &mit, &files);
    let list = [
        ("mit", Instead::Standard),
        ("part", Instead::SameRepository("mit")),
    ];
    let (_, problems) = sample.collect(&list);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems
        .iter()
        .all(|p| p.contains("has a license file now")));
}

#[test]
fn a_checked_in_text_replaces_the_standard_one() {
    let mut sample = Sample::new();
    sample.add("mit", "MIT", &[("MIT", STANDARD_MIT)], &[]);
    let list = [("mit", Instead::Standard)];
    let folder = sample.dir.path().join(without_text::FOLDER);
    fs::create_dir_all(folder.join("mit")).unwrap();
    let real = "Copyright Ann\nPermission is hereby granted, free of charge";
    fs::write(folder.join("mit/LICENSE"), real).unwrap();
    let (found, problems) = sample.collect(&list);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(found[0].texts[0].title, "MIT");
    assert_eq!(found[0].texts[0].body, real);
    assert!(found[0].notes[0].contains("from its repository"));

    fs::write(folder.join("mit/LICENSE"), "404: Not Found").unwrap();
    fs::create_dir_all(folder.join("gone")).unwrap();
    let (_, problems) = sample.collect(&list);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].contains("third_party/licenses/mit/LICENSE is not a text of MIT"));
    assert!(problems[1].starts_with("third_party/licenses/gone is not used"));
}

#[test]
fn native_code_and_mpl_are_reported() {
    let mut sample = Sample::new();
    let files = [("LICENSE", "mpl"), ("lib/x.lib", "")];
    sample.add("a", "MPL-2.0", &[("MPL-2.0", "mpl")], &files);
    let (found, problems) = sample.collect(&[]);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("crate a 1.0.0 has the native code lib/x.lib"));
    assert_eq!(
        found[0].notes,
        ["Its source code is at the crates.io link."]
    );
}

#[test]
fn an_old_entry_for_native_code_is_a_problem() {
    let mut problems = Vec::new();
    let sample = Sample::new();
    let entry = Reviewed {
        package: ("gone", "1.0.0"),
        start: "lib/",
        why: "a test",
    };
    components(
        sample.dir.path(),
        &BTreeSet::new(),
        vec![sample.about()],
        &[],
        &[entry],
        &mut problems,
    )
    .unwrap();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].starts_with("gone 1.0.0, lib/ (a test) is in REVIEWED"));
}
