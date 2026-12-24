//! Helpers of the file phase tests: a scanner over the real disk (`RealFs`
//! is in `sk-scan`, which `sk-backup` must not depend on, SPEC-01 §4.2) and a
//! phase over a temporary folder under `<workspace>/target/tmp`.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_core::env::Environment;
use sk_core::events::Event;
use sk_core::fs::{
    CloudState, DirEntryInfo, EntryKind, EntryMeta, Exclusion, FsError, FsScanner, PathFilter,
    Readability, ReparseKind, WalkControl, WalkOptions, WalkStats,
};
use sk_core::model::{Category, Finding, FindingId, Score, Sensitivity, Target};
use sk_core::path::starts_with_ci;
use sk_core::template::PathTemplate;
use sk_core::CancellationToken;
use tempfile::TempDir;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::{EntryLog, FilePhase, FilesError, FilesState, Progress};
use crate::sink::{ArchiveSink, DirSink, SinkEntry, SinkError};
use crate::{ManifestEntry, RetryPolicy};

#[cfg(windows)]
fn attributes(meta: &fs::Metadata) -> u32 {
    std::os::windows::fs::MetadataExt::file_attributes(meta)
}

#[cfg(not(windows))]
fn attributes(_: &fs::Metadata) -> u32 {
    0
}

/// Depth-first walk of the disk with the filters of SPEC-03 §4.1.
#[derive(Debug, Default)]
pub(crate) struct DiskFs {
    /// Files reported as cloud-only.
    pub cloud_only: Vec<PathBuf>,
}

impl DiskFs {
    fn walk_dir(
        &self,
        dir: &Path,
        rel: &Path,
        depth: u32,
        opts: &WalkOptions,
        visit: &mut dyn FnMut(&DirEntryInfo) -> WalkControl,
        stats: &mut WalkStats,
    ) -> bool {
        let Ok(children) = self.read_dir(dir) else {
            stats.errors += 1;
            return true;
        };
        for mut entry in children {
            entry.rel = rel.join(&entry.rel);
            entry.depth = depth;
            // A link to a folder is a folder for the filters, as in `RealFs`.
            let walked = entry.meta.kind == EntryKind::Dir;
            let is_dir = walked || entry.meta.attrs & 0x10 != 0;
            let name = entry.path.file_name().unwrap();
            let glob_path = entry.rel.to_string_lossy().replace('\\', "/");
            let matches = |set: &Option<globset::GlobSet>, default| {
                set.as_ref().map_or(default, |g| g.is_match(&glob_path))
            };
            let excluded = match opts.excludes.check(&entry.path, name, is_dir) {
                Exclusion::Keep => false,
                Exclusion::Exclude => true,
                Exclusion::ExcludeIfSibling(sibling) => dir.join(sibling).exists(),
                Exclusion::ExcludeIfChild(child) => entry.path.join(child).exists(),
            };
            if excluded
                || matches(&opts.exclude, false)
                || !(is_dir || matches(&opts.include, true))
            {
                continue;
            }
            stats.entries += 1;
            match visit(&entry) {
                WalkControl::Stop => return false,
                WalkControl::SkipDir => continue,
                WalkControl::Continue => {}
            }
            if walked && !self.walk_dir(&entry.path, &entry.rel, depth + 1, opts, visit, stats) {
                return false;
            }
        }
        true
    }
}

impl FsScanner for DiskFs {
    fn metadata(&self, path: &Path) -> Result<EntryMeta, FsError> {
        let meta = fs::symlink_metadata(path)?;
        let kind = if meta.file_type().is_symlink() {
            EntryKind::Reparse(ReparseKind::Symlink)
        } else if meta.is_dir() {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        Ok(EntryMeta {
            kind,
            size: meta.len(),
            mtime: meta.modified().ok().map(Into::into),
            ctime: meta.created().ok().map(Into::into),
            attrs: attributes(&meta),
            cloud: if self.cloud_only.iter().any(|p| p == path) {
                CloudState::CloudOnly
            } else {
                CloudState::Local
            },
        })
    }

    fn exists(&self, path: &Path) -> bool {
        self.metadata(path).is_ok()
    }

    fn read_dir(&self, path: &Path) -> Result<Vec<DirEntryInfo>, FsError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(path)? {
            let path = entry?.path();
            out.push(DirEntryInfo {
                rel: path.file_name().unwrap().into(),
                depth: 1,
                meta: self.metadata(&path)?,
                path,
            });
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    fn walk(
        &self,
        root: &Path,
        opts: &WalkOptions,
        visit: &mut dyn FnMut(&DirEntryInfo) -> WalkControl,
        cancel: &CancellationToken,
    ) -> Result<WalkStats, FsError> {
        self.metadata(root)?;
        if cancel.is_cancelled() {
            return Err(FsError::Cancelled);
        }
        let mut stats = WalkStats::default();
        self.walk_dir(root, Path::new(""), 1, opts, visit, &mut stats);
        Ok(stats)
    }

    fn read_head(&self, _: &Path, _: usize) -> Result<Vec<u8>, FsError> {
        unreachable!("the backup reads files itself")
    }

    fn read_small(&self, _: &Path, _: usize) -> Result<Vec<u8>, FsError> {
        unreachable!("the backup reads files itself")
    }

    fn probe_readable(&self, _: &Path) -> Readability {
        unreachable!("the backup opens files itself")
    }
}

/// Excludes folders named `node_modules`, `bin` next to `app.csproj`, everything under `paths` and what
/// `user_paths` match, like `sk_scan::ExcludeSet`; the default is `names_only`.
#[derive(Debug, Default)]
pub(crate) struct TestExcludes {
    pub paths: Vec<PathBuf>,
    /// User globs on the absolute `/`-separated path.
    pub user_paths: globset::GlobSet,
}

impl PathFilter for TestExcludes {
    fn check(&self, abs: &Path, name: &OsStr, is_dir: bool) -> Exclusion {
        let path = abs.to_string_lossy().replace('\\', "/");
        if (is_dir && name == "node_modules")
            || self.user_paths.is_match(path)
            || self.paths.iter().any(|p| starts_with_ci(abs, p))
        {
            Exclusion::Exclude
        } else if is_dir && name == "bin" {
            Exclusion::ExcludeIfSibling("app.csproj")
        } else {
            Exclusion::Keep
        }
    }
}

/// A fake profile on disk and everything a phase over it needs.
pub(super) struct World {
    pub dir: TempDir,
    pub env: Environment,
    pub fs: DiskFs,
    pub excludes: Arc<dyn PathFilter>,
    pub excludes_names_only: Arc<dyn PathFilter>,
    pub retry: RetryPolicy,
    pub cancel: CancellationToken,
}

/// What a finished phase left.
pub(super) struct Outcome {
    pub result: Result<(), FilesError>,
    pub state: FilesState,
    pub entries: Vec<ManifestEntry>,
    pub events: UnboundedReceiver<Event>,
}

impl World {
    pub fn new() -> Self {
        let base =
            std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"))
                .unwrap();
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("sk-backup-files-")
            .tempdir_in(&base)
            .unwrap();
        let env = Environment::fake(&dir.path().join("pc"));
        Self {
            dir,
            env,
            fs: DiskFs::default(),
            excludes: Arc::new(TestExcludes::default()),
            excludes_names_only: Arc::new(TestExcludes::default()),
            retry: RetryPolicy {
                attempts: 2,
                delays_ms: vec![10],
            },
            cancel: CancellationToken::new(),
        }
    }

    /// The absolute path of a template.
    pub fn path(&self, template: &str) -> PathBuf {
        PathTemplate::parse(template)
            .unwrap()
            .resolve(&self.env, &Default::default())
            .remove(0)
    }

    pub fn write(&self, template: &str, content: &[u8]) -> PathBuf {
        let path = self.path(template);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    pub fn set(&self, root: &str, include: &[&str], exclude: &[&str]) -> Finding {
        let owned = |globs: &[&str]| globs.iter().map(|g| (*g).to_owned()).collect();
        finding(Target::FileSet {
            root: PathTemplate::parse(root).unwrap(),
            resolved: self.path(root),
            include: owned(include),
            exclude: owned(exclude),
        })
    }

    pub fn file(&self, path: &str) -> Finding {
        finding(Target::File {
            path: PathTemplate::parse(path).unwrap(),
            resolved: self.path(path),
        })
    }

    /// The folder a `run` writes into.
    pub fn out(&self) -> PathBuf {
        self.dir.path().join("out")
    }

    /// Writes all `findings` into the `dir` container [`out`](Self::out).
    pub fn run(&self, findings: &[Finding]) -> Outcome {
        let mut sink = DirSink::create(&self.out()).unwrap();
        self.run_into(&mut sink, findings)
    }

    pub fn run_into(&self, sink: &mut dyn ArchiveSink, findings: &[Finding]) -> Outcome {
        let selection: BTreeSet<FindingId> = findings.iter().map(|f| f.id.clone()).collect();
        self.run_selected(sink, findings, &selection)
    }

    pub fn run_selected(
        &self,
        sink: &mut dyn ArchiveSink,
        findings: &[Finding],
        selection: &BTreeSet<FindingId>,
    ) -> Outcome {
        let log_path = self.dir.path().join("entries.jsonl");
        let mut log = EntryLog::create(&log_path).unwrap();
        let (tx, events) = unbounded_channel();
        let mut progress = Progress::new(tx, 0, 0);
        let mut state = FilesState::default();
        let result = FilePhase {
            env: &self.env,
            scanner: &self.fs,
            excludes: &self.excludes,
            excludes_names_only: &self.excludes_names_only,
            retry: &self.retry,
            cancel: &self.cancel,
            sink,
            log: &mut log,
            progress: &mut progress,
            state: &mut state,
        }
        .run(findings, selection);
        let entries = fs::read_to_string(&log_path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        Outcome {
            result,
            state,
            entries,
            events,
        }
    }
}

impl Outcome {
    /// Source templates of the entries, in write order.
    pub fn sources(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.source.as_str()).collect()
    }
}

pub(crate) fn finding(target: Target) -> Finding {
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::AppData,
        app: None,
        title: "test".to_owned(),
        evidence: vec![],
        stats: None,
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: true,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

pub(super) fn ranked(mut finding: Finding, category: Category, value: f32) -> Finding {
    finding.category = category;
    finding.score = Some(Score {
        value,
        components: Default::default(),
    });
    finding
}

/// A sink that runs a hook on every file and can fail like a full disk.
pub(super) struct HookSink<F: FnMut(&str) -> Result<(), SinkError> + Send>(pub F);

impl<F: FnMut(&str) -> Result<(), SinkError> + Send> ArchiveSink for HookSink<F> {
    fn add_file(
        &mut self,
        entry: &SinkEntry<'_>,
        content: &mut dyn Read,
        _: &CancellationToken,
    ) -> Result<u64, SinkError> {
        (self.0)(entry.archive_path)?;
        io::copy(content, &mut io::sink()).map_err(SinkError::Source)
    }

    fn add_dir(&mut self, entry: &SinkEntry<'_>) -> Result<(), SinkError> {
        (self.0)(entry.archive_path)
    }

    fn size(&self) -> u64 {
        0
    }

    fn seal(&mut self) -> Result<u64, SinkError> {
        unreachable!("only the session finishes a container")
    }
    fn reopen(&mut self) -> Result<(), SinkError> {
        unreachable!("only the session finishes a container")
    }
    fn retract(&mut self, _: &str) -> Result<(), SinkError> {
        unreachable!("only the session finishes a container")
    }
    fn finish(self: Box<Self>) -> Result<u64, SinkError> {
        Ok(0)
    }
}
