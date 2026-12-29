//! Looks at the place of a file right before it is written (SPEC-13 §4.2, §5): since the plan
//! the user, or another program, may have changed anything there.

use std::path::{Path, PathBuf};

use sk_backup::{EntryKind, ManifestEntry};
use sk_core::path::{eq_ci, starts_with_ci};
use time::OffsetDateTime;

use super::files::FilePhase;
use super::report::RestoreErrorCode;
use super::stop::Stop;
use crate::mapping::Spot;
use crate::plan::claims::{key, Key};
use crate::plan::decide::{content, Decision};
use crate::plan::folders::{examine, Existing};
use crate::plan::hash::parse;
use crate::plan::{BlockReason, ConflictStrategy};

impl FilePhase<'_> {
    /// Where `target` is now, with its real path. Nothing of it is remembered from the plan.
    pub(super) fn look(&self, target: &Path) -> Result<(Spot, PathBuf), BlockReason> {
        let name = target.file_name();
        let folder = target.parent();
        let (Some(folder), Some(name)) = (folder, name) else {
            // The root of a drive as an empty folder.
            let spot = self.guard.look(target, None)?;
            let real = spot.folder();
            return Ok((spot, real));
        };
        let spot = self.guard.look(folder, Some(name))?;
        let real = spot.folder().join(name);
        if self.own.iter().any(|own| starts_with_ci(&real, own)) {
            return Err(BlockReason::ProtectedLocation);
        }
        // The journal is JSON, so a path in it must be Unicode.
        if real.to_str().is_none() {
            return Err(BlockReason::InvalidPath);
        }
        Ok((spot, real))
    }

    /// What to do with a file, as `plan()` decides, but with what is there now.
    pub(super) fn decide(
        &mut self,
        entry: &ManifestEntry,
        strategy: ConflictStrategy,
        spot: &Spot,
        real: &Path,
    ) -> Result<(Decision, Existing), Stop> {
        // A folder without access cannot be examined, but maybe what is in it.
        let is_folder = matches!(
            examine(&spot.base),
            Existing::Folder | Existing::File { size: None, .. }
        );
        if !is_folder {
            return Ok((Decision::no_folder(), Existing::Missing));
        }
        let existing = match spot.missing.is_empty() {
            true => examine(real),
            false => Existing::Missing,
        };
        let key = key(real);
        // Never replaces what this restore has written.
        if let Some(own) = self
            .written
            .get(&key)
            .filter(|_| existing != Existing::Missing)
        {
            let same = own.is_some() && content(entry) == *own;
            let decision = match same {
                true => Decision::identical(None),
                false => Decision::mismatch(ConflictStrategy::Rename),
            };
            return Ok((decision, existing));
        }
        if entry.kind == EntryKind::Dir {
            return Ok((Decision::dir(existing, strategy), existing));
        }
        let decision = match existing {
            Existing::Missing => Decision::Create,
            Existing::Folder | Existing::Link { .. } => Decision::mismatch(strategy),
            Existing::File { size, mtime } => {
                let same = size == Some(entry.size) && self.is_same(entry, real, key, mtime)?;
                match same {
                    true => Decision::identical(mtime),
                    false => Decision::different(entry, mtime, strategy),
                }
            }
        };
        Ok((decision, existing))
    }

    /// Whether the file `real`, which has the size of the entry, has its content too.
    fn is_same(
        &mut self,
        entry: &ManifestEntry,
        real: &Path,
        key: Key,
        mtime: Option<OffsetDateTime>,
    ) -> Result<bool, Stop> {
        let expected = parse(entry.blake3.as_deref());
        let hashes = &self.backup.hashes;
        if let Some(known) = mtime.and_then(|mtime| hashes.get(key, entry.size, mtime)) {
            return Ok(Some(known) == expected);
        }
        let compared = self
            .hasher
            .compare(hashes, real, key, entry.size, expected)
            // The only error.
            .map_err(|_| Stop::Cancelled)?;
        Ok(compared.is_some_and(|compared| compared.same))
    }

    /// Why nothing of this kind may be written now.
    pub(super) fn obstacle(&self, entry: &ManifestEntry, spot: &Spot) -> Option<RestoreErrorCode> {
        if self.running.contains_key(&entry.finding_id) {
            return Some(RestoreErrorCode::AppRunning);
        }
        let is_full = !self.full.is_empty()
            && (self.tools.volume_of)(&spot.base)
                .is_ok_and(|volume| self.full.iter().any(|root| eq_ci(root, &volume.root)));
        (is_full && entry.kind == EntryKind::File).then_some(RestoreErrorCode::InsufficientSpace)
    }
}
