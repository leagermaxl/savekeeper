use std::fs;
use std::path::Path;
use std::time::SystemTime;

use super::*;
use crate::{tree_hash, FakeProfile};

fn secs_from_now(path: &Path) -> u64 {
    let modified = fs::metadata(path).unwrap().modified().unwrap();
    match SystemTime::now().duration_since(modified) {
        Ok(d) => d.as_secs(),
        Err(e) => e.duration().as_secs(),
    }
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

#[test]
fn launchers_fill_the_environment() {
    let profile = FakeProfile::from_yaml(
        r#"
launchers:
  steam: { root: "Program Files (x86)/Steam", users: ["12345678"] }
  epic: { users: ["abc"] }
tree:
  - path: "{STEAM}/config/loginusers.vdf"
    size: 3
"#,
    )
    .unwrap();
    let root = profile.root.path();
    let steam_root = root.join("Program Files (x86)").join("Steam");
    let launchers = &profile.env.launchers;
    assert_eq!(launchers.len(), 2);
    let epic = &launchers[0];
    assert_eq!((epic.id.as_str(), &epic.root), ("epic", &None));
    assert_eq!(epic.user_ids[0].id, "abc");
    assert_eq!(epic.user_ids[0].alt_id, None);
    let steam = &launchers[1];
    assert_eq!(steam.id, "steam");
    assert_eq!(steam.root.as_deref(), Some(steam_root.as_path()));
    assert_eq!(steam.user_ids[0].id, "12345678");
    assert_eq!(
        steam.user_ids[0].alt_id.as_deref(),
        Some("76561197972611406")
    );
    assert!(steam.games.is_empty());
    assert!(steam_root.join("config/loginusers.vdf").is_file());
    assert_eq!(
        profile.path("{STEAM}/config"),
        steam_root.join("config").as_path()
    );
}

#[test]
fn samples_are_copied() {
    let profile = FakeProfile::from_yaml(
        r#"
tree:
  - path: "{HOME}/a/loginusers.vdf"
    sample: "steam/loginusers.vdf"
  - path: "{HOME}/b/copy_1.vdf"
    sample: 'steam\loginusers.vdf'
    repeat: 2
"#,
    )
    .unwrap();
    let sample = fs::read(fixtures_dir().join("samples/steam/loginusers.vdf")).unwrap();
    for template in [
        "{HOME}/a/loginusers.vdf",
        "{HOME}/b/copy_1.vdf",
        "{HOME}/b/copy_2.vdf",
    ] {
        assert_eq!(fs::read(profile.path(template)).unwrap(), sample);
    }
}

#[test]
fn git_repos_have_commits_remote_and_dirty_state() {
    let profile = FakeProfile::from_yaml(
        r#"
tree:
  - path: "{HOME}/p/plain/.git"
    git: { commits: 2 }
  - path: "{HOME}/p/pushed/.git"
    git: { commits: 3, dirty: true, remote: "https://example.com/pushed.git", unpushed: 1 }
  - path: "{HOME}/p/local/.git"
    git: { commits: 2, remote: "https://example.com/local.git", unpushed: 2 }
  - path: "{HOME}/p/empty/.git"
    git: { commits: 0, dirty: true }
"#,
    )
    .unwrap();
    let repo = |name: &str| profile.path(&format!("{{HOME}}/p/{name}"));

    let plain = repo("plain");
    assert_eq!(read(plain.join(".git/HEAD")), "ref: refs/heads/main\n");
    assert_eq!(
        read(plain.join("README.md")),
        "# plain\n\nchange 1\nchange 2\n"
    );
    assert!(plain.join(".git/index").is_file());
    let head = read(plain.join(".git/refs/heads/main"));
    let head = head.trim();
    assert_eq!(head.len(), 40);
    let object = plain.join(".git/objects").join(&head[..2]).join(&head[2..]);
    assert!(object.is_file(), "{}", object.display());
    assert!(!read(plain.join(".git/config")).contains("[remote"));

    let pushed = repo("pushed");
    assert_eq!(
        read(pushed.join("README.md")),
        "# pushed\n\nchange 1\nchange 2\nchange 3\nuncommitted change\n"
    );
    let config = read(pushed.join(".git/config"));
    assert!(config.contains("[remote \"origin\"]\n\turl = https://example.com/pushed.git\n"));
    assert!(config.contains("[branch \"main\"]\n\tremote = origin\n"));
    let local = read(pushed.join(".git/refs/heads/main"));
    let remote = read(pushed.join(".git/refs/remotes/origin/main"));
    assert_ne!(local, remote);

    let local = repo("local");
    let config = read(local.join(".git/config"));
    assert!(config.contains("[remote \"origin\"]"));
    assert!(!config.contains("[branch"));
    assert!(!local.join(".git/refs/remotes/origin/main").exists());

    let empty = repo("empty");
    assert!(!empty.join(".git/refs/heads/main").exists());
    assert!(!empty.join(".git/index").exists());
    assert_eq!(read(empty.join("README.md")), "uncommitted change\n");
}

#[test]
fn git_repos_are_deterministic() {
    let src = "tree:\n  - path: \"{HOME}/r/.git\"\n    git: { commits: 3, dirty: true, remote: u, unpushed: 1 }\n";
    let a = FakeProfile::from_yaml(src).unwrap();
    let b = FakeProfile::from_yaml(src).unwrap();
    let hashes = tree_hash(a.root.path());
    assert!(hashes.keys().any(|k| k.ends_with(".git/index")));
    assert_eq!(hashes, tree_hash(b.root.path()));
}

#[test]
fn attributes_are_set_on_windows_only() {
    let profile = FakeProfile::from_yaml(
        r#"
tree:
  - path: "{DESKTOP}/desktop.ini"
    size: 10
    attrs: [hidden, system, readonly]
    mtime: "-1d"
"#,
    )
    .unwrap();
    let path = profile.path("{DESKTOP}/desktop.ini");
    let meta = fs::metadata(&path).unwrap();
    assert_eq!(meta.len(), 10);
    assert!(secs_from_now(&path).abs_diff(86_400) < 60);
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        assert_eq!(meta.file_attributes() & 0x7, 0x7);
    }
    #[cfg(not(windows))]
    assert!(!meta.permissions().readonly());
}

#[test]
fn copy_tree_keeps_contents_and_attributes_but_not_times() {
    let src = FakeProfile::from_yaml(
        r#"
tree:
  - path: "{HOME}/a/b/old.txt"
    size: 1 KiB
    mtime: "-10d"
    attrs: [readonly]
  - path: "{HOME}/c/.git"
    git: { commits: 1 }
"#,
    )
    .unwrap();
    let dest = tempfile::TempDir::new().unwrap();
    copy_tree(src.root.path(), dest.path(), &HashMap::new()).unwrap();
    assert_eq!(tree_hash(src.root.path()), tree_hash(dest.path()));
    let copy = dest.path().join("Users/user/a/b/old.txt");
    assert!(secs_from_now(&copy) < 60);
    // Empty known folders are copied too.
    assert!(dest.path().join("Users/user/Videos").is_dir());
    #[cfg(windows)]
    assert!(fs::metadata(&copy).unwrap().permissions().readonly());
}

/// `actions/cache` restores the fixture cache without hidden and system.
#[cfg(windows)]
#[test]
fn attributes_lost_by_the_cache_are_set_again() {
    use std::os::windows::fs::MetadataExt;
    let plain = "tree:\n  - path: \"{DESKTOP}/desktop.ini\"\n    size: 10\n";
    let src = FakeProfile::from_yaml(plain).unwrap();
    let spec = ProfileSpec::parse(&format!("{plain}    attrs: [hidden, system]\n")).unwrap();
    let items = spec
        .items(OffsetDateTime::now_utc(), Format::Profile)
        .unwrap();
    let dest = tempfile::TempDir::new().unwrap();
    let env = environment(&spec, dest.path()).unwrap();
    let attributes = described_attributes(&env, dest.path(), &items).unwrap();
    copy_tree(src.root.path(), dest.path(), &attributes).unwrap();
    let copy = resolve(&env, dest.path(), "{DESKTOP}/desktop.ini").unwrap();
    let meta = fs::metadata(copy).unwrap();
    assert_eq!(meta.len(), 10);
    assert_eq!(meta.file_attributes() & 0x7, 0x6);
}

#[test]
fn materialize_profile_needs_an_empty_destination() {
    let dest = tempfile::TempDir::new().unwrap();
    fs::write(dest.path().join("x"), "x").unwrap();
    let err = materialize_profile("empty", dest.path()).unwrap_err();
    assert!(err.contains("is not empty"), "{err}");
    let err = materialize_profile("no-such-profile", dest.path()).unwrap_err();
    assert!(err.contains("cannot read fixture"), "{err}");
}

#[test]
fn materialize_profile_creates_the_destination() {
    let dir = tempfile::TempDir::new().unwrap();
    let dest = dir.path().join("out").join("empty");
    let env = materialize_profile("empty", &dest).unwrap();
    assert_eq!(env, Environment::fake(&dest));
    assert!(dest.join("Users/user/AppData/Roaming").is_dir());
    assert!(tree_hash(&dest).is_empty());
}

/// Every profile and its expected findings are valid, without writing
/// anything: `huge` is only expanded.
#[test]
fn all_profiles_are_valid() {
    let root = Path::new(if cfg!(windows) { r"D:\fake" } else { "/fake" });
    let mut manual = Vec::new();
    for entry in fs::read_dir(fixtures_dir().join("profiles")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let spec = ProfileSpec::parse(&read(&path)).unwrap();
        let env = environment(&spec, root).unwrap();
        let items = spec
            .items(OffsetDateTime::now_utc(), Format::Profile)
            .unwrap();
        let mut paths: Vec<&str> = items
            .iter()
            .map(|item| match item {
                Item::File(f) => f.path.as_str(),
                Item::Dir(d) => d.path.as_str(),
                Item::Repo(r) => r.path.as_str(),
            })
            .collect();
        // Resolving a million paths is slow; one in a hundred is enough.
        for path in paths.iter().step_by(if spec.manual { 100 } else { 1 }) {
            resolve(&env, root, path).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let count = paths.len();
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), count, "{name}: duplicate paths");
        if spec.manual {
            manual.push((name, count));
        }
    }
    assert_eq!(manual, [("huge".to_owned(), 1_000_000)]);
}

/// Every expected finding points at something the profile creates.
#[test]
fn expected_findings_match_their_profiles() {
    let root = Path::new(if cfg!(windows) { r"D:\fake" } else { "/fake" });
    for name in ["gamer", "developer", "office", "messy"] {
        let spec = ProfileSpec::parse(&read_profile(name).unwrap().1).unwrap();
        let env = environment(&spec, root).unwrap();
        let paths: Vec<PathBuf> = spec
            .items(OffsetDateTime::now_utc(), Format::Profile)
            .unwrap()
            .iter()
            .map(|item| match item {
                Item::File(f) => resolve(&env, root, &f.path).unwrap(),
                Item::Dir(d) => resolve(&env, root, &d.path).unwrap(),
                Item::Repo(r) => resolve(&env, root, &r.path).unwrap(),
            })
            .collect();
        let expected = crate::expected_findings(name);
        assert!(!expected.is_empty(), "{name}");
        for finding in expected {
            let path = resolve(&env, root, finding.path.as_str()).unwrap();
            assert!(
                paths.iter().any(|p| p.starts_with(&path)),
                "{name}: {}",
                finding.path
            );
        }
    }
}

#[test]
fn manual_profiles_are_not_loaded_by_tests() {
    assert_eq!(is_manual_profile("huge"), Ok(true));
    assert_eq!(is_manual_profile("messy"), Ok(false));
    assert!(is_manual_profile("no-such-profile").is_err());
    let loaded = std::panic::catch_unwind(|| FakeProfile::load("huge"));
    assert!(loaded.is_err());
}

#[cfg(windows)]
#[test]
fn manual_profiles_are_refused_on_drive_c() {
    // The guard itself first: if it breaks, the test stops before a million files are written.
    let dest = Path::new(r"C:\savekeeper-huge-refused");
    assert!(refuse_drive_c(dest).is_err());
    for dest in [r"c:\x", r"\\?\C:\x"] {
        assert!(refuse_drive_c(Path::new(dest)).is_err(), "{dest}");
    }
    assert_eq!(refuse_drive_c(Path::new(r"D:\x")), Ok(()));
    let err = materialize_profile("huge", dest).unwrap_err();
    assert!(err.contains("on drive C:"), "{err}");
    assert!(!dest.exists());
}

#[test]
fn non_utf8_names_exist_on_linux_only() {
    let profile = FakeProfile::from_yaml(
        "tree:\n  - path: \"{HOME}/a/note.txt\"\n    size: 3\n    mtime: \"-1d\"\n    non_utf8: true\n  - path: \"{HOME}/a/plain.txt\"\n",
    )
    .unwrap();
    let names: Vec<_> = fs::read_dir(profile.path("{HOME}/a"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    let invalid = names.iter().filter(|n| n.to_str().is_none()).count();
    let expected = usize::from(cfg!(target_os = "linux"));
    assert_eq!((names.len(), invalid), (1 + expected, expected));
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        assert!(names.iter().any(|n| n.as_bytes() == b"note\xFF.txt"));
    }
}
