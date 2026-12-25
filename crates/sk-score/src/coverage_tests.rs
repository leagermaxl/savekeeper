use sk_core::model::{Category, Sensitivity, Target};
use sk_core::template::PathTemplate;

use crate::coverage::nest_same_path;
use crate::nested_tests::{env, file, fileset, finding, resolve};
use crate::{coverage, merge_nested, Coverage, NESTED_TAG};

fn of(target: &Target, folder: &str) -> Coverage {
    coverage(target, &resolve(&PathTemplate::parse(folder).unwrap()))
}

#[test]
fn coverage_table() {
    use Coverage::{Full, None, Partial};
    let cases: &[(&[&str], &[&str], &str, Coverage)] = &[
        // The root itself.
        (&[], &[], r"{APPDATA}\Foo", Full),
        (&["**"], &[], r"{APPDATA}\Foo", Full),
        (&["*.ini"], &[], r"{APPDATA}\Foo", None),
        (&["*"], &[], r"{APPDATA}\Foo", None),
        (&[], &["*.log"], r"{APPDATA}\Foo", Partial),
        // A folder below it.
        (&[], &[], r"{APPDATA}\foo\Data\Sub", Full),
        (&["Data/**"], &[], r"{APPDATA}\Foo\Data", Full),
        (&["Data/*"], &[], r"{APPDATA}\Foo\Data", None),
        (&[], &["Data/**"], r"{APPDATA}\Foo\Data", None),
        (&[], &["data"], r"{APPDATA}\Foo\Data\Sub", None),
        // Excludes elsewhere do not matter, those that may match inside do.
        (&[], &["Cache/**", "*.log"], r"{APPDATA}\Foo\Data", Full),
        (&[], &["Data/Cache"], r"{APPDATA}\Foo\Data", Partial),
        (&[], &[r"data\*.tmp"], r"{APPDATA}\Foo\Data", Partial),
        (&[], &["**/Cache"], r"{APPDATA}\Foo\Data", Partial),
        (&[], &["{Data/a,b}"], r"{APPDATA}\Foo\Data", Partial),
        // Elsewhere.
        (&[], &[], r"{APPDATA}\Foobar", None),
        (&[], &[], r"{APPDATA}", None),
    ];
    for (include, exclude, folder, expected) in cases {
        let target = fileset(r"{APPDATA}\Foo", include, exclude);
        assert_eq!(
            of(&target, folder),
            *expected,
            "{include:?} {exclude:?} {folder}"
        );
    }
    assert_eq!(of(&file(r"{APPDATA}\Foo"), r"{APPDATA}\Foo"), None);
}

/// Whatever the ids and the categories, the partial sets on the path of the
/// parent end up in it, once, and are taken from where they were.
#[test]
fn same_path_sets_are_nested_into_the_parent() {
    for exclude in ["a", "b", "c", "d"] {
        let mut parent = finding(
            fileset(r"{APPDATA}\Foo\Bar", &[], &[]),
            Category::Unknown,
            "user",
        );
        parent.default_selected = true;
        let mut part = finding(
            fileset(r"{APPDATA}\Foo\Bar", &["**"], &[exclude]),
            Category::GameSave,
            "part",
        );
        part.sensitivity = Sensitivity::High;
        let outer = finding(
            fileset(r"{APPDATA}\Foo", &[], &[]),
            Category::AppData,
            "outer",
        );
        let inner = finding(
            fileset(r"{APPDATA}\Foo\Bar\In", &[], &[]),
            Category::GameSave,
            "inner",
        );
        let (id, part_id) = (parent.id.clone(), part.id.clone());
        let mut findings = vec![part, parent, outer, inner];
        merge_nested(&mut findings, &env());
        nest_same_path(&mut findings, &id);

        let by = |title: &str| findings.iter().find(|f| f.title == title).unwrap();
        assert!(by("user").children.contains(&part_id), "{exclude}");
        assert_eq!(by("user").sensitivity, Sensitivity::High);
        assert!(!by("outer").children.contains(&part_id), "{exclude}");
        assert!(by("part").children.is_empty() || !by("part").children.contains(&id));
        let nested = by("part").tags.iter().filter(|t| *t == NESTED_TAG).count();
        assert_eq!(nested, 1, "{exclude}");

        let before = findings.clone();
        nest_same_path(&mut findings, &id);
        assert_eq!(findings, before, "idempotent");
    }
}
