//! Folders with an ignored part (T-07-14) whose rest was not seen whole: an
//! unreadable subfolder or files below the depth of a summary (12). Data that
//! may be there never disappears without a finding.

use std::path::Path;
use std::sync::Arc;

use sk_core::collector::CollectOutput;
use sk_core::fs::{
    DirEntryInfo, EntryMeta, FsError, FsScanner, Readability, WalkControl, WalkOptions, WalkStats,
};
use sk_core::model::Category;
use sk_core::CancellationToken;
use sk_scan::MemFs;

use super::tests::{at, ctx, exclude_of, files, one, run_claimed, APPDATA};

const PACKAGE: &str = "Users/user/AppData/Local/Packages/Some.App_1";
/// Folders between a folder and a file that is 14 levels below it.
const DEEP: &str = "1/2/3/4/5/6/7/8/9/10/11/12/13";

/// A `MemFs` whose folders named `Locked` cannot be read.
struct Locked(MemFs);

impl FsScanner for Locked {
    fn metadata(&self, path: &Path) -> Result<EntryMeta, FsError> {
        self.0.metadata(path)
    }
    fn exists(&self, path: &Path) -> bool {
        self.0.exists(path)
    }
    fn read_dir(&self, path: &Path) -> Result<Vec<DirEntryInfo>, FsError> {
        if path.ends_with("Locked") {
            return Err(FsError::AccessDenied);
        }
        self.0.read_dir(path)
    }
    fn walk(
        &self,
        root: &Path,
        opts: &WalkOptions,
        visit: &mut dyn FnMut(&DirEntryInfo) -> WalkControl,
        cancel: &CancellationToken,
    ) -> Result<WalkStats, FsError> {
        let mut errors = 0;
        let mut stats = self.0.walk(
            root,
            opts,
            &mut |e| {
                let control = visit(e);
                if e.path.ends_with("Locked") {
                    errors += 1;
                    return WalkControl::SkipDir;
                }
                control
            },
            cancel,
        )?;
        stats.errors += errors;
        Ok(stats)
    }
    fn read_head(&self, path: &Path, max: usize) -> Result<Vec<u8>, FsError> {
        self.0.read_head(path, max)
    }
    fn read_small(&self, path: &Path, max: usize) -> Result<Vec<u8>, FsError> {
        self.0.read_small(path, max)
    }
    fn probe_readable(&self, path: &Path) -> Readability {
        self.0.probe_readable(path)
    }
}

/// All heuristics over files of 100 bytes in `folder`.
async fn run(folder: &str, paths: &[&str], ignored: &str, claimed: &[&str]) -> CollectOutput {
    let paths: Vec<String> = paths.iter().map(|p| format!("{folder}/{p}")).collect();
    let sized: Vec<(&str, u64)> = paths.iter().map(|p| (p.as_str(), 100)).collect();
    let mut ctx = ctx(MemFs::new(), &[ignored], &[]);
    ctx.scanner = Arc::new(Locked(files(&sized)));
    run_claimed(&ctx, claimed).await
}

#[tokio::test]
async fn saves_that_cannot_be_read_are_still_saves() {
    let paths = [
        "SystemAppData/wgs/Old/a",
        "SystemAppData/wgs/Locked/a",
        "LocalState/a.bin",
    ];
    let ignored = r"{LOCALAPPDATA}\Packages\Some.App_1\SystemAppData\wgs\Old";
    let out = run(PACKAGE, &paths, ignored, &[]).await;
    let f = one(&out, PACKAGE);
    assert_eq!(f.category, Category::GameSave);
    assert_eq!(f.evidence[0].message_key, "heuristic.uwp_saves");
}

#[tokio::test]
async fn a_store_package_not_seen_whole_is_kept() {
    let deep = format!("LocalState/{DEEP}/a.bin");
    let ignored = r"{LOCALAPPDATA}\Packages\Some.App_1\LocalState\Old";
    for (rest, seen) in [("LocalState/Locked/a", 0), (deep.as_str(), 1)] {
        let out = run(PACKAGE, &["LocalState/Old/a", rest], ignored, &[]).await;
        let f = one(&out, PACKAGE);
        assert_eq!(f.evidence[0].message_key, "heuristic.uwp_package", "{rest}");
        let [summary] = out.unknown_summaries.as_slice() else {
            panic!("{rest}: {:?}", out.unknown_summaries)
        };
        assert_eq!(summary.file_count, seen, "{rest}");
        assert_eq!(summary.truncated, seen == 0, "{rest}");
    }
}

#[tokio::test]
async fn a_folder_not_seen_whole_is_kept() {
    let app = format!("{APPDATA}/App");
    let deep = format!("{DEEP}/a.bin");
    let rule = format!("{app}/Rule");
    for rest in ["Locked/a", deep.as_str()] {
        // Nothing else, or a folder of a rule next to it (§4.2.4).
        for claimed in [&[][..], &[rule.as_str()]] {
            let paths = ["Old/a", "Rule/a", rest];
            let paths: Vec<&str> = paths
                .into_iter()
                .filter(|p| *p != "Rule/a" || !claimed.is_empty())
                .collect();
            let out = run(&app, &paths, r"{APPDATA}\App\Old", claimed).await;
            let f = one(&out, &app);
            assert_eq!(f.category, Category::Unknown, "{paths:?}");
            assert_eq!(exclude_of(f)[0], "Old", "{paths:?}");
            assert_eq!(out.unknown_summaries.len(), 1, "{paths:?}");
        }
    }
}

/// `{PROGRAMDATA}` keeps folders in use only; one that shows no recent file
/// because it was not seen whole may be in use.
#[tokio::test]
async fn a_program_data_folder_not_seen_whole_is_kept() {
    let env = super::tests::env();
    let data = env
        .known_folder(sk_core::env::KnownFolder::ProgramData)
        .unwrap();
    let rel: Vec<_> = data
        .strip_prefix(at("x").parent().unwrap())
        .unwrap()
        .components()
        .map(|c| c.as_os_str().to_str().unwrap())
        .collect();
    let folder = format!("{}/Tool", rel.join("/"));
    let ignored = r"{PROGRAMDATA}\Tool\Old";
    let out = run(&folder, &["Old/a", "Locked/a"], ignored, &[]).await;
    assert_eq!(exclude_of(one(&out, &folder)), ["Old"]);
    let out = run(&folder, &["Old/a"], ignored, &[]).await;
    assert!(out.findings.is_empty(), "{:?}", out.findings);
}
