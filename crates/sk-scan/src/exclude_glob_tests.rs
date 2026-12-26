use std::sync::Arc;

use sk_core::env::Environment;

use super::*;
use crate::{
    CancellationToken, ExcludeSet, Exclusion, FsScanner, MemFs, PathFilter, WalkControl,
    WalkOptions,
};

/// Names that are special in globs, in `trim()` or in case folding.
const AWKWARD: &[&str] = &[
    "Games",
    "[Old] games",
    "a[b",
    "a]b",
    "[]",
    "[!a]",
    "[^a]",
    "[a-z]",
    "{a,b}",
    "a{b",
    "a}b",
    "!important!",
    "!",
    "[{!}]",
    "a, b - c ^ d",
    "My Games (x86)",
    "Игры и Фото",
    "ЁЖ [2024]",
    "ゲーム",
    "İstanbul",
    "ΟΔΟΣ",
    "ends with space ",
    "ends with nbsp\u{a0}",
    " starts with space",
    ".hidden",
    "a..b",
];

fn base() -> PathBuf {
    PathBuf::from(if cfg!(windows) { r"D:\Data" } else { "/data" })
}

fn set(glob: &str) -> ExcludeSet {
    let root = if cfg!(windows) { r"C:\fake" } else { "/fake" };
    ExcludeSet::with_user(&Environment::fake(Path::new(root)), &[glob.to_owned()]).unwrap()
}

fn excluded(set: &ExcludeSet, path: &Path) -> bool {
    set.check(path, path.file_name().unwrap_or_default(), true) == Exclusion::Exclude
}

#[test]
fn folder_with_awkward_name_is_excluded_and_restored() {
    for name in AWKWARD {
        let folder = base().join(name);
        let glob = folder_exclude_glob(&folder);
        check_exclude_glob(&glob).unwrap_or_else(|e| panic!("{glob}: {e}"));
        assert_eq!(
            folder_of_exclude_glob(&glob).as_deref(),
            Some(folder.as_path()),
            "{glob}"
        );

        let set = set(&glob);
        assert!(excluded(&set, &folder), "{glob}");
        assert!(excluded(&set, &folder.join("sub").join("x")), "{glob}");
        assert!(!excluded(&set, &base()), "{glob}");
        assert!(!excluded(&set, &base().join(format!("{name}2"))), "{glob}");
        assert!(!excluded(&set, &base().join("x").join(name)), "{glob}");
        for other in AWKWARD.iter().filter(|o| *o != name) {
            assert!(!excluded(&set, &base().join(other)), "{glob} {other}");
        }
    }
}

/// The same through a walk: only the picked folder disappears.
#[test]
fn walk_skips_only_the_picked_folder() {
    let mut fs = MemFs::new();
    for name in [
        "[Old] {a,b} !x",
        "O {a,b} !x",
        "[Old] a !x",
        "Игры",
        "ИГРЫ 2",
    ] {
        let file = base().join(name).join("save.dat");
        fs.add_file(&file.to_string_lossy(), 1, "", None);
    }
    let walk = |picked: &str| {
        let opts = WalkOptions {
            max_depth: 32,
            max_entries: 1000,
            follow_links: false,
            excludes: Arc::new(set(&folder_exclude_glob(&base().join(picked)))),
            include: None,
            exclude: None,
            threads: 1,
        };
        let mut seen = Vec::new();
        fs.walk(
            &base(),
            &opts,
            &mut |e| {
                seen.push(e.rel.to_string_lossy().into_owned());
                WalkControl::Continue
            },
            &CancellationToken::new(),
        )
        .unwrap();
        seen
    };
    for picked in ["[Old] {a,b} !x", "Игры"] {
        let seen = walk(picked);
        assert_eq!(seen.len(), 8, "{seen:?}");
        assert!(!seen.iter().any(|s| s.starts_with(picked)), "{seen:?}");
    }
}

#[test]
fn separators_at_the_end_do_not_matter() {
    let plain = folder_exclude_glob(&base());
    let mut text = base().into_os_string();
    text.push("/");
    assert_eq!(folder_exclude_glob(Path::new(&text)), plain);
    let folder = folder_of_exclude_glob(&format!("  {plain}/ ")).unwrap();
    assert_eq!(folder.as_os_str(), base().as_os_str());
}

#[cfg(windows)]
#[test]
fn windows_folders() {
    for (folder, glob, below, outside) in [
        (r"D:\", r"D:\", r"D:\x", r"E:\x"),
        (r"D:\Games\", r"D:\Games", r"D:\games\x", r"D:\Games2"),
        (
            "D:/Games/a[1]",
            r"D:\Games\a[[]1[]]",
            r"D:\Games\a[1]\x",
            r"D:\Games\a1",
        ),
        (r"\\?\D:\Games", r"D:\Games", r"\\?\D:\Games\x", r"D:\x"),
        (
            r"\\NAS\Фото",
            r"\\NAS\Фото",
            r"\\nas\фото\x",
            r"\\nas\фото2\x",
        ),
        (
            r"\\nas\d$\{a}",
            r"\\nas\d$\[{]a[}]",
            r"\\nas\d$\{A}\x",
            r"\\nas\d$\a",
        ),
        (
            r"\\?\UNC\nas\share\a",
            r"\\nas\share\a",
            r"\\nas\share\a\x",
            r"\\nas\share\b",
        ),
    ] {
        let folder = Path::new(folder);
        assert_eq!(folder_exclude_glob(folder), glob);
        assert_eq!(check_exclude_glob(glob), Ok(()), "{glob}");
        let restored = folder_of_exclude_glob(glob).unwrap();
        assert!(sk_core::path::eq_ci(&restored, folder), "{restored:?}");
        let set = set(glob);
        assert!(excluded(&set, folder), "{glob}");
        assert!(excluded(&set, Path::new(below)), "{glob}");
        assert!(!excluded(&set, Path::new(outside)), "{glob}");
    }
    // Typed by hand.
    assert_eq!(
        folder_of_exclude_glob("d:/Games/"),
        Some(PathBuf::from(r"d:\Games"))
    );
}

#[test]
fn patterns_are_not_folders() {
    let base = folder_exclude_glob(&base());
    for tail in [
        r"\**", r"\*", r"\a?", r"\[ab]", r"\[!a]", r"\[!]", r"\[a", r"\[", r"\{a,b}", r"\a}",
        r"\[/]", r"\..\x", r"\[Ё]", r"\\x",
    ] {
        let glob = format!("{base}{tail}");
        assert_eq!(folder_of_exclude_glob(&glob), None, "{glob}");
    }
    for glob in [
        "",
        "  ",
        "*.iso",
        "node_modules",
        "D:",
        r"build\out",
        r"**\build\out",
        r"D:\**",
        r"D:x\y",
    ] {
        assert_eq!(folder_of_exclude_glob(glob), None, "{glob}");
    }
}

#[test]
fn globs_matching_everything_are_rejected() {
    for glob in [
        "*",
        "**",
        "*.*",
        "***",
        "?*",
        " * ",
        "{*,a}",
        "[!.]*",
        r"**\*",
        r"**\**",
        r"**\",
        r"**\*.*",
        r"*\**",
        r"*\*",
        r"*:\**",
        r"?:\**",
        r"[c-z]:\*",
        "**/*",
    ] {
        assert_eq!(
            check_exclude_glob(glob),
            Err(ExcludeGlobError::MatchesEverything),
            "{glob}"
        );
    }
}

#[test]
fn useful_globs_are_accepted() {
    for glob in [
        "*.iso",
        r"D:\**",
        r"D:\",
        r"D:\*",
        r"D:\Video\**",
        r"**\*.iso",
        r"*\Video\**",
        r"**\build\out",
        r"{D,E}:\**",
        "*e*",
        "*7*",
        "*a*.*",
        "~*",
        "node_modules",
        r"\\nas\**",
        "",
        "  ",
    ] {
        assert_eq!(check_exclude_glob(glob), Ok(()), "{glob}");
    }
}

#[test]
fn bad_globs_are_syntax_errors() {
    for glob in ["[a", "{a", "a}", "[z-a]", r"D:\[Old\**", r"D:\{a"] {
        assert!(
            matches!(check_exclude_glob(glob), Err(ExcludeGlobError::Syntax(_))),
            "{glob}"
        );
    }
}

#[test]
fn typed_globs_ignore_the_case_of_any_letter() {
    let dir = base().join("Старые ИГРЫ");
    assert!(excluded(&set("СТАРЫЕ*"), &dir));
    assert!(excluded(&set("**/старые Игры"), &dir));
    assert!(!excluded(&set("НОВЫЕ*"), &dir));
}
