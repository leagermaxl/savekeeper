//! File phase of a backup (SPEC-10 §4.3, step 3): writes the files of the
//! selected `FileSet` and `File` findings into the container.
//!
//! Findings go in order of importance ([`plan`]). A `FileSet` is enumerated
//! by `FsScanner::walk` and every file is copied right from the visitor, so
//! no list of files is built (NFR-10-02): the manifest entries go to
//! `entries.jsonl` ([`entry_log`]), and [`FilesState`] keeps only what the
//! session needs later. A file that cannot be read is recorded and the phase
//! goes on (principle P7); only cancellation and a failed write stop it.

mod entry_log;
mod excludes;
mod links;
mod plan;
mod progress;
mod retry;
mod save;
mod state;

use std::collections::{BTreeSet, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_core::env::Environment;
use sk_core::events::BackupPhase;
use sk_core::fs::{
    DirEntryInfo, EntryKind as FsEntryKind, EntryMeta, FsError, FsScanner, PathFilter, ReparseKind,
    WalkControl, WalkOptions,
};
use sk_core::model::{Finding, FindingId, Target};
use sk_core::template::{PathTemplate, Token};
use sk_core::CancellationToken;

use crate::archive_path::{file_entry, file_set_entry, finding_dir, ArchivePath};
use crate::sink::ArchiveSink;
use crate::{ErrorCode, ManifestError, RetryPolicy};

pub(crate) use entry_log::{EntryLog, Lines};
use excludes::Filters;
pub(crate) use links::without_user_name;
pub(crate) use plan::by_importance;
use plan::{rel_string, Globs, Item, ItemKind, Plan, Rivals, Saved};
pub(crate) use progress::Progress;
pub use retry::RetryOutcome;
pub(crate) use save::{rejection, OPEN_ONCE};
pub(crate) use state::{ExportWarning, FileJob, FilesState, FindingOutcome, LockedFile};

/// `FILE_ATTRIBUTE_DIRECTORY`.
const ATTR_DIRECTORY: u32 = 0x10;

/// Why the phase stopped before the end. After a cancel, [`FilesState`] and
/// `entries.jsonl` describe exactly what is in the container; after a failed
/// write the last entry may be missing in them.
#[derive(Debug, thiserror::Error)]
pub(crate) enum FilesError {
    /// Cancelled by the user (FR-10-08).
    #[error("cancelled")]
    Cancelled,
    /// The backup cannot be written: disk full, target lost (§5).
    #[error("cannot write the backup: {0}")]
    Target(#[source] io::Error),
    /// `entries.jsonl` is not what was written into it. Only `finalize` checks that.
    #[error("entries.jsonl cannot be used: {0}")]
    EntryLog(#[source] io::Error),
    /// The written container cannot be read back. Only `finalize` does that.
    #[error("cannot read the backup back: {0}")]
    Unreadable(#[source] io::Error),
}

/// The file phase and what it works with.
pub(crate) struct FilePhase<'a> {
    /// For path templates.
    pub env: &'a Environment,
    /// Enumerates the files.
    pub scanner: &'a dyn FsScanner,
    /// Global exclusions, the same as in the Measure phase.
    pub excludes: &'a Arc<dyn PathFilter>,
    /// The same set without full-path exclusions, for findings whose root one
    /// of those covers (SPEC-03 §4.5).
    pub excludes_names_only: &'a Arc<dyn PathFilter>,
    /// Retries of locked files (FR-10-05).
    pub retry: &'a RetryPolicy,
    /// Cancellation of the backup.
    pub cancel: &'a CancellationToken,
    /// The container.
    pub sink: &'a mut dyn ArchiveSink,
    /// `entries.jsonl`.
    pub log: &'a mut EntryLog,
    /// Progress of the backup.
    pub progress: &'a mut Progress,
    /// Result.
    pub state: &'a mut FilesState,
}

/// A `FileSet` while it is walked.
struct SetWalk<'w> {
    finding: &'w Finding,
    root: &'w Path,
    globs: &'w Globs,
    rivals: Rivals<'w, 'w>,
    /// Folders whose listing failed and is recorded; without those the walk
    /// could list after all.
    unreadable: HashSet<PathBuf>,
}

impl FilePhase<'_> {
    /// Writes the files of the selected `findings`.
    ///
    /// On an error the finding being written is marked `interrupted`, and the
    /// findings after it are missing in [`FilesState::findings`].
    pub fn run(
        &mut self,
        findings: &[Finding],
        selection: &BTreeSet<FindingId>,
    ) -> Result<(), FilesError> {
        let filters = Filters {
            full: self.excludes,
            names_only: self.excludes_names_only,
        };
        let plan = Plan::new(findings, selection, filters);
        if !plan.items.is_empty() && !self.cancel.is_cancelled() {
            self.progress.phase(BackupPhase::Files);
        }
        let mut result = Ok(());
        for (index, item) in plan.items.iter().enumerate() {
            if self.cancel.is_cancelled() {
                result = Err(FilesError::Cancelled);
                break;
            }
            let id = &item.finding.id;
            let locked_before = self.state.locked.len();
            self.state.outcome(id);
            let excludes = filters.of(item.explicit_root);
            result = self.write_item(item, excludes, plan.rivals(index));
            if result.is_err() {
                self.state.outcome(id).interrupted = true;
                break;
            }
            self.find_lockers(locked_before);
            self.check_empty(item);
        }
        // Entries written before a stop belong to the kept `.partial` too.
        let flushed = self.log.flush().map_err(FilesError::Target);
        result.and(flushed)
    }

    fn write_item(
        &mut self,
        item: &Item<'_>,
        excludes: &Arc<dyn PathFilter>,
        rivals: Rivals<'_, '_>,
    ) -> Result<(), FilesError> {
        match &item.kind {
            ItemKind::File if rivals.save(item.root, Saved::File) => {
                self.state.outcome(&item.finding.id).saved_elsewhere = true;
                Ok(())
            }
            ItemKind::File => self.write_single(item),
            ItemKind::Set(Err(message)) => {
                self.root_error(item, ErrorCode::Io, message.clone());
                Ok(())
            }
            ItemKind::Set(Ok(globs)) => self.write_set(item, globs, excludes, rivals),
        }
    }

    /// `Target::File`.
    fn write_single(&mut self, item: &Item<'_>) -> Result<(), FilesError> {
        let meta = match self.scanner.metadata(item.root) {
            Ok(meta) => meta,
            Err(FsError::NotFound) => return Ok(()), // `check_empty` records it.
            Err(e) => {
                self.root_error(item, fs_error_code(&e), e.to_string());
                return Ok(());
            }
        };
        let archive = file_entry(&item.finding.id, item.root);
        let source = root_source(item.finding, item.root, self.env);
        match classify(&meta) {
            Class::Dir => {
                self.root_error(item, ErrorCode::Io, "not a regular file".to_owned());
                Ok(())
            }
            Class::File => self.write_file(item.finding, item.root, source, archive, &meta),
            Class::Link => {
                self.write_link(item.finding, item.root, item.root, source, archive, &meta)
            }
        }
    }

    /// `Target::FileSet`.
    fn write_set(
        &mut self,
        item: &Item<'_>,
        globs: &Globs,
        excludes: &Arc<dyn PathFilter>,
        rivals: Rivals<'_, '_>,
    ) -> Result<(), FilesError> {
        let id = &item.finding.id;
        match self.scanner.metadata(item.root) {
            // A link is not followed even as the root; `check_empty` reports
            // that nothing was saved.
            Ok(meta) if classify(&meta) == Class::Link => {
                let archive = ArchivePath {
                    path: finding_dir(id),
                    original_name: None,
                    non_utf8: false,
                };
                let source = root_source(item.finding, item.root, self.env);
                return self.write_link(
                    item.finding,
                    item.root,
                    item.root,
                    source,
                    Some(archive),
                    &meta,
                );
            }
            Err(FsError::NotFound) => return Ok(()), // `check_empty` records it.
            _ => {}
        }
        let options = WalkOptions {
            // No limits: a backup must not drop files silently. Links are not
            // entered, so there are no cycles.
            max_depth: u32::MAX,
            max_entries: u64::MAX,
            follow_links: false,
            excludes: Arc::clone(excludes),
            include: globs.include.clone(),
            exclude: globs.exclude.clone(),
            // Listing runs next to copying from the same drive.
            threads: 1,
        };
        let mut walk = SetWalk {
            finding: item.finding,
            root: item.root,
            globs,
            rivals,
            unreadable: HashSet::new(),
        };
        let mut stopped = None;
        let (scanner, cancel) = (self.scanner, self.cancel);
        let walked = scanner.walk(
            item.root,
            &options,
            &mut |entry| match self.visit(&mut walk, entry) {
                Ok(control) => control,
                Err(e) => {
                    stopped = Some(e);
                    WalkControl::Stop
                }
            },
            cancel,
        );
        if let Some(e) = stopped {
            return Err(e);
        }
        let recorded = walk.unreadable.len() as u64;
        match walked {
            Ok(stats) if stats.errors > recorded => {
                let (code, message) = match scanner.read_dir(item.root) {
                    Err(e) => (fs_error_code(&e), e.to_string()),
                    Ok(_) => (
                        ErrorCode::Io,
                        format!("{} entries could not be listed", stats.errors - recorded),
                    ),
                };
                self.root_error(item, code, message);
            }
            Ok(_) | Err(FsError::NotFound) => {}
            Err(FsError::Cancelled) => return Err(FilesError::Cancelled),
            Err(e) => self.root_error(item, fs_error_code(&e), e.to_string()),
        }
        Ok(())
    }

    /// Handles one entry of a walk.
    fn visit(
        &mut self,
        walk: &mut SetWalk<'_>,
        entry: &DirEntryInfo,
    ) -> Result<WalkControl, FilesError> {
        if self.cancel.is_cancelled() {
            return Err(FilesError::Cancelled);
        }
        if !walk.unreadable.is_empty() {
            if let Some(folder) = entry.path.parent() {
                walk.unreadable.remove(folder);
            }
        }
        let class = classify(&entry.meta);
        let is_dir = class == Class::Dir;
        // The walk itself applies `include` to files and links to files only.
        let what = if class == Class::Link && entry.meta.attrs & ATTR_DIRECTORY != 0 {
            Saved::FolderLink
        } else {
            Saved::File
        };
        if is_dir && walk.rivals.save_tree(&entry.path) {
            self.state.outcome(&walk.finding.id).saved_elsewhere = true;
            return Ok(WalkControl::SkipDir);
        }
        if !is_dir && walk.rivals.save(&entry.path, what) {
            self.state.outcome(&walk.finding.id).saved_elsewhere = true;
            return Ok(WalkControl::Continue);
        }

        let finding = walk.finding;
        let source = entry_source(finding, walk.root, entry, self.env);
        let archive = file_set_entry(&finding.id, &entry.rel);
        match class {
            Class::File => self.write_file(finding, &entry.path, source, archive, &entry.meta)?,
            Class::Link => {
                self.write_link(
                    finding,
                    &entry.path,
                    walk.root,
                    source,
                    archive,
                    &entry.meta,
                )?;
            }
            Class::Dir => match self.scanner.read_dir(&entry.path) {
                // An empty folder has no files to imply it. With `include` the
                // finding means certain files, not the folders around them.
                Ok(children) if children.is_empty() && walk.globs.include.is_none() => {
                    if !walk.rivals.save(&entry.path, Saved::EmptyFolder) {
                        self.write_empty_dir(finding, source, archive, &entry.meta)?;
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    walk.unreadable.insert(entry.path.clone());
                    self.error(&finding.id, source, fs_error_code(&e), e.to_string());
                }
            },
        }
        Ok(WalkControl::Continue)
    }

    /// Records a finding without files (§5): `skipped` and `not_found`.
    fn check_empty(&mut self, item: &Item<'_>) {
        let outcome = self.state.outcome(&item.finding.id);
        let nothing = outcome.files == 0
            && !outcome.saved_elsewhere
            && outcome.locked == 0
            && outcome.errors == 0;
        if nothing {
            outcome.empty = true;
            self.root_error(
                item,
                ErrorCode::NotFound,
                "the finding has no files to save".to_owned(),
            );
        }
    }

    /// Records an error of the whole finding.
    fn root_error(&mut self, item: &Item<'_>, code: ErrorCode, message: String) {
        let source = root_source(item.finding, item.root, self.env);
        self.error(&item.finding.id, source, code, message);
    }

    /// Records an error of one path.
    fn error(&mut self, id: &FindingId, source: PathTemplate, code: ErrorCode, message: String) {
        self.state.outcome(id).errors += 1;
        self.state.errors.push(ManifestError {
            finding_id: Some(id.clone()),
            source: Some(source),
            code,
            message,
        });
    }
}

/// How an entry is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    File,
    Dir,
    /// Symlink, junction or another reparse point: only recorded.
    Link,
}

/// Cloud placeholders are files and folders, not links (SPEC-03 §4.2).
fn classify(meta: &EntryMeta) -> Class {
    match meta.kind {
        FsEntryKind::File => Class::File,
        FsEntryKind::Dir => Class::Dir,
        FsEntryKind::Reparse(ReparseKind::CloudPlaceholder) => {
            if meta.attrs & ATTR_DIRECTORY != 0 {
                Class::Dir
            } else {
                Class::File
            }
        }
        FsEntryKind::Reparse(_) => Class::Link,
    }
}

fn fs_error_code(e: &FsError) -> ErrorCode {
    match e {
        FsError::NotFound => ErrorCode::NotFound,
        FsError::AccessDenied => ErrorCode::AccessDenied,
        FsError::SharingViolation => ErrorCode::Locked,
        FsError::CloudOnly => ErrorCode::CloudOnly,
        FsError::Cancelled => ErrorCode::Cancelled,
        FsError::TooLarge | FsError::Io(_) => ErrorCode::Io,
    }
}

/// The template of the finding's root for the manifest: the one of the target
/// (it may hold tokens such as `{GAME_DIR}` that restore needs) if it starts
/// with a root token, else derived from the path, so that a literal path never
/// gets into the manifest while a token covers it.
pub(crate) fn root_source(finding: &Finding, root: &Path, env: &Environment) -> PathTemplate {
    match &finding.target {
        Target::FileSet { root: template, .. } | Target::File { path: template, .. }
            if has_single_root(template) =>
        {
            template.clone()
        }
        _ => path_template(root, env),
    }
}

/// The template of an entry of a `FileSet`: the template of the root plus the
/// relative path.
fn entry_source(
    finding: &Finding,
    root: &Path,
    entry: &DirEntryInfo,
    env: &Environment,
) -> PathTemplate {
    let root = root_source(finding, root, env);
    let rel = escape_braces(&rel_string(&entry.rel));
    PathTemplate::parse(&format!("{}\\{rel}", root.as_str()))
        .unwrap_or_else(|_| path_template(&entry.path, env))
}

/// The template of an absolute path, with the braces in its names escaped.
pub(crate) fn path_template(path: &Path, env: &Environment) -> PathTemplate {
    let template = PathTemplate::from_path(path, env);
    let is_root = |start: &str| {
        PathTemplate::parse(start)
            .is_ok_and(|t| t.tokens().next().is_some_and(|token| token.is_root()))
    };
    let root_end = match template.as_str().find('}') {
        Some(end) if is_root(&template.as_str()[..=end]) => end + 1,
        _ => 0,
    };
    let (root, names) = template.as_str().split_at(root_end);
    PathTemplate::parse(&format!("{root}{}", escape_braces(names))).unwrap_or(template)
}

/// `{` and `}` in file names become `%7B` and `%7D` (§4.3): a name that reads
/// like a token (`{FOO}`) would make the whole manifest unreadable. Restore
/// takes the real name from `archive_path`.
fn escape_braces(names: &str) -> String {
    names.replace('{', "%7B").replace('}', "%7D")
}

/// Whether `template` starts with a root token and names a single path.
fn has_single_root(template: &PathTemplate) -> bool {
    template.tokens().next().is_some_and(|t| t.is_root())
        && !template.as_str().contains('*')
        && !template.tokens().any(|t| t == Token::SteamUserId)
}

#[cfg(test)]
mod rival_tests;
#[cfg(test)]
pub(crate) mod test_fs;
#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
mod win_tests;
