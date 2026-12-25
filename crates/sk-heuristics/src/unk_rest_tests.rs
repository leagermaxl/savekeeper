//! Tests of settings next to a cache (T-07-16, SPEC-07 §4.5): the rest of a
//! `CacheLike` folder decides its category, folders of junk alone stay `Cache`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use sk_core::env::KnownFolder;
use sk_core::fs::{
    DirEntryInfo, EntryMeta, FsError, FsScanner, Readability, WalkControl, WalkOptions, WalkStats,
};
use sk_core::model::{Category, Finding};
use sk_core::path::eq_ci;
use sk_core::CancellationToken;
use sk_scan::MemFs;

use super::tests::{abs, excludes_of, file, one, Setup, MIB};

const MTIME: &str = "2026-01-01T00:00:00Z";
const APP_DATA: KnownFolder = KnownFolder::AppData;

fn fs_of(files: &[(&str, u64)]) -> MemFs {
    let mut fs = MemFs::new();
    for (rel, size) in files {
        file(&mut fs, APP_DATA, rel, *size, MTIME);
    }
    fs
}

/// The finding at `{APPDATA}\Player` when it holds `files`.
fn player(files: &[(&str, u64)]) -> Finding {
    let out = Setup::new(fs_of(files)).run();
    one(&out, &abs(APP_DATA, "Player")).clone()
}

fn assert_verdict(f: &Finding, category: Category, reason: &str, confidence: f32) {
    assert_eq!(f.category, category, "{f:?}");
    assert_eq!(f.evidence[0].message_key, reason);
    assert!((f.evidence[0].confidence - confidence).abs() < 1e-6);
}

#[test]
fn settings_next_to_a_small_cache_are_a_config() {
    let f = player(&[
        ("Player/prefs.json", 1024),
        ("Player/Cache/f_1", 4096),
        ("Player/Cache/f_2", 4096),
    ]);
    assert_verdict(&f, Category::AppConfig, "heuristic.config_like", 0.6);
    // Below 1 MiB junk stays in the finding (T-07-13).
    assert!(excludes_of(&f).is_empty());
    // The evidence is about the rest.
    assert_eq!(f.evidence[0].message_args["files"], "1");
    assert_eq!(f.evidence[0].message_args["bytes"], "1024");
}

#[test]
fn a_large_cache_is_excluded_from_the_config() {
    let f = player(&[
        ("Player/prefs.json", 1024),
        ("Player/Cache/a", 30 * MIB),
        ("Player/Cache/b", 30 * MIB),
        ("Player/logs/a.log", 2 * MIB),
        ("Player/Temp/a", 1024),
    ]);
    assert_verdict(&f, Category::AppConfig, "heuristic.config_like", 0.6);
    let mut excludes = excludes_of(&f).to_vec();
    excludes.sort();
    assert_eq!(excludes, ["Cache", "logs"]);
}

/// The size of the excluded cache does not make the finding `huge`.
#[test]
fn tags_come_from_the_rest() {
    let f = player(&[
        ("Player/prefs.json", 1024),
        ("Player/Cache/a", 60 * 1024 * MIB),
    ]);
    assert_eq!(f.category, Category::AppConfig);
    assert!(f.tags.is_empty(), "{:?}", f.tags);
}

#[test]
fn folders_of_junk_alone_stay_cache() {
    let cases: [&[(&str, u64)]; 5] = [
        &[("Player/Cache/a", 4096), ("Player/Cache/b", 4096)],
        &[("Player/logs/a.log", 4096), ("Player/logs/b.log", 4096)],
        // Settings inside a junk folder do not save it.
        &[
            ("Player/logs/settings.json", 512),
            ("Player/logs/a.log", 4096),
        ],
        // The rest is logs, too.
        &[("Player/Cache/a", 4096), ("Player/run.log", 512)],
        // The rest is unknown.
        &[("Player/Cache/a", 4096), ("Player/data.bin", 512)],
    ];
    for files in cases {
        let f = player(files);
        assert_verdict(&f, Category::Cache, "heuristic.junk.cache_like", 0.75);
        assert!(excludes_of(&f).is_empty(), "{files:?}");
    }
}

/// A cache name of the folder itself (row 1) is not looked into.
#[test]
fn a_folder_named_as_a_cache_stays_cache() {
    let out = Setup::new(fs_of(&[
        ("Crashpad/settings.json", 512),
        ("Crashpad/Cache/a", 4096),
    ]))
    .run();
    let f = one(&out, &abs(APP_DATA, "Crashpad"));
    assert_verdict(f, Category::Cache, "heuristic.junk.cache_name", 0.9);
}

/// Claimed settings are saved by their own finding: the rest is only junk.
#[test]
fn claimed_paths_are_not_part_of_the_rest() {
    let files = [
        ("Player/config/prefs.json", 512),
        ("Player/config/more/keys.json", 512),
        ("Player/state.bin", 512),
        ("Player/Cache/a", 4 * MIB),
    ];
    let mut setup = Setup::new(fs_of(&files));
    setup.claimed.insert(abs(APP_DATA, "Player/config"));
    let out = setup.run();
    let f = one(&out, &abs(APP_DATA, "Player"));
    assert_verdict(f, Category::Cache, "heuristic.junk.cache_like", 0.75);
    assert_eq!(excludes_of(f), ["config"]);
}

/// With H-JUNK off the settings are still found, only without `exclude`.
#[test]
fn no_excludes_when_h_junk_is_off() {
    let mut setup = Setup::new(fs_of(&[
        ("Player/prefs.json", 1024),
        ("Player/Cache/a", 4 * MIB),
    ]));
    setup.cfg.enabled.junk = false;
    let out = setup.run();
    let f = one(&out, &abs(APP_DATA, "Player"));
    assert_eq!(f.category, Category::AppConfig);
    assert!(excludes_of(f).is_empty());
}

type Roots = Arc<Mutex<Vec<PathBuf>>>;

/// `MemFs` that records the walked roots and cancels in the `cancel_at`-th walk.
struct Walks {
    inner: MemFs,
    roots: Roots,
    cancel_at: Option<usize>,
}

impl FsScanner for Walks {
    fn metadata(&self, path: &Path) -> Result<EntryMeta, FsError> {
        self.inner.metadata(path)
    }
    fn exists(&self, path: &Path) -> bool {
        self.inner.exists(path)
    }
    fn read_dir(&self, path: &Path) -> Result<Vec<DirEntryInfo>, FsError> {
        self.inner.read_dir(path)
    }
    fn walk(
        &self,
        root: &Path,
        opts: &WalkOptions,
        visit: &mut dyn FnMut(&DirEntryInfo) -> WalkControl,
        cancel: &CancellationToken,
    ) -> Result<WalkStats, FsError> {
        let mut roots = self.roots.lock().unwrap();
        roots.push(root.to_path_buf());
        if self.cancel_at == Some(roots.len()) {
            cancel.cancel();
        }
        self.inner.walk(root, opts, visit, cancel)
    }
    fn read_head(&self, path: &Path, max: usize) -> Result<Vec<u8>, FsError> {
        self.inner.read_head(path, max)
    }
    fn read_small(&self, path: &Path, max: usize) -> Result<Vec<u8>, FsError> {
        self.inner.read_small(path, max)
    }
    fn probe_readable(&self, path: &Path) -> Readability {
        self.inner.probe_readable(path)
    }
}

fn recording(files: &[(&str, u64)], cancel_at: Option<usize>) -> (Setup, Roots) {
    let roots = Roots::default();
    let mut setup = Setup::new(MemFs::new());
    setup.fs = Box::new(Walks {
        inner: fs_of(files),
        roots: Arc::clone(&roots),
        cancel_at,
    });
    (setup, roots)
}

/// NFR-07-01: a second walk only for a row 2 folder with junk subfolders and
/// something next to them.
#[test]
fn only_mixed_folders_are_summarized_twice() {
    let (setup, roots) = recording(
        &[
            ("Player/prefs.json", 1024),
            ("Player/Cache/a", 4096),
            ("OnlyCache/Cache/a", 4096),
            ("Agent/logs/a.log", 4096),
            ("LooseLogs/a.log", 4096),
            ("Settings/a.json", 1024),
            ("Unknown/a.bin", 4096),
        ],
        None,
    );
    setup.run();
    let roots = roots.lock().unwrap();
    let walks = |name: &str| {
        let path = abs(APP_DATA, name);
        roots.iter().filter(|r| eq_ci(r, &path)).count()
    };
    assert_eq!(walks("Player"), 2);
    for name in ["OnlyCache", "Agent", "LooseLogs", "Settings", "Unknown"] {
        assert_eq!(walks(name), 1, "{name}");
    }
}

/// Cancelled in the second walk: no finding, and the run ends.
#[test]
fn the_second_walk_is_cancellable() {
    let files = [
        ("Player/prefs.json", 1024),
        ("Player/Cache/a", 4096),
        ("Zeta/a.json", 1024),
    ];
    let (setup, roots) = recording(&files, Some(2));
    let out = setup.run();
    assert_eq!(roots.lock().unwrap().len(), 2);
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert!(out.claimed.is_empty());
}
