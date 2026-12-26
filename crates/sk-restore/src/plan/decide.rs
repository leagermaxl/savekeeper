//! What happens to one file (SPEC-13 FR-13-06, FR-13-07).

use sk_backup::{EntryKind, ManifestEntry};
use time::{Duration, OffsetDateTime};

use super::folders::Existing;
use super::hash::parse;
use super::types::{ConflictKind, ConflictStrategy, FileAction, Step};

/// FAT and exFAT keep the time of a file to 2 seconds.
const TIME_PRECISION: Duration = Duration::seconds(2);

/// What to do with a file, before a free name is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Decision {
    Create,
    /// Something is there.
    Conflict(ConflictKind, Option<OffsetDateTime>, Resolution),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Resolution {
    Overwrite,
    Rename,
    Skip,
    SkipIdentical,
}

impl Decision {
    pub fn identical(mtime: Option<OffsetDateTime>) -> Self {
        Self::Conflict(ConflictKind::Identical, mtime, Resolution::SkipIdentical)
    }

    /// Another content is there.
    pub fn different(
        entry: &ManifestEntry,
        existing: Option<OffsetDateTime>,
        strategy: ConflictStrategy,
    ) -> Self {
        let kind = compare_times(entry.mtime, existing);
        let resolution = match strategy {
            ConflictStrategy::Skip => Resolution::Skip,
            ConflictStrategy::Overwrite => Resolution::Overwrite,
            ConflictStrategy::Rename => Resolution::Rename,
            ConflictStrategy::NewerWins if kind == ConflictKind::TargetOlder => {
                Resolution::Overwrite
            }
            ConflictStrategy::NewerWins => Resolution::Skip,
        };
        Self::Conflict(kind, existing, resolution)
    }

    /// Something of another kind is there. A whole folder or a link of the user is never
    /// replaced, whatever the strategy is.
    pub fn mismatch(strategy: ConflictStrategy) -> Self {
        let resolution = match strategy {
            ConflictStrategy::Rename => Resolution::Rename,
            _ => Resolution::Skip,
        };
        Self::Conflict(ConflictKind::TypeMismatch, None, resolution)
    }

    /// A folder it needs is a file: there is no place for it under any name.
    pub fn no_folder() -> Self {
        Self::Conflict(ConflictKind::TypeMismatch, None, Resolution::Skip)
    }

    /// Two entries of the backup have the same place: both are kept, because the second one
    /// would replace the first without a trace.
    pub fn keep_both(entry: &ManifestEntry, other: Option<&ManifestEntry>) -> Self {
        let Some(other) = other else {
            return Self::Conflict(ConflictKind::TypeMismatch, None, Resolution::Rename);
        };
        let same = content(entry).is_some_and(|saved| content(other) == Some(saved));
        if same {
            return Self::identical(other.mtime);
        }
        let kind = if entry.kind == other.kind {
            compare_times(entry.mtime, other.mtime)
        } else {
            ConflictKind::TypeMismatch
        };
        Self::Conflict(kind, other.mtime, Resolution::Rename)
    }

    /// An empty folder.
    pub fn dir(existing: Existing, strategy: ConflictStrategy) -> Self {
        match existing {
            Existing::Missing => Self::Create,
            Existing::Folder | Existing::Link { to_folder: true } => Self::identical(None),
            Existing::File { .. } | Existing::Link { .. } => Self::mismatch(strategy),
        }
    }

    /// The step, unless a free name is needed.
    pub fn step(self) -> Option<Step> {
        let Self::Conflict(kind, existing, resolution) = self else {
            return Some(Step {
                action: FileAction::Create,
                conflict: None,
            });
        };
        let action = match resolution {
            Resolution::Overwrite => FileAction::Overwrite,
            Resolution::Skip => FileAction::Skip,
            Resolution::SkipIdentical => FileAction::SkipIdentical,
            Resolution::Rename => return None,
        };
        Some(Step {
            action,
            conflict: Some((kind, existing)),
        })
    }

    pub fn conflict(self) -> Option<(ConflictKind, Option<OffsetDateTime>)> {
        match self {
            Self::Create => None,
            Self::Conflict(kind, existing, _) => Some((kind, existing)),
        }
    }
}

/// What an entry holds: size and hash of a file, nothing for an empty folder.
pub(super) type Content = Option<(u64, [u8; 32])>;

/// `None` if it is unknown, because the manifest has no hash.
pub(super) fn content(entry: &ManifestEntry) -> Option<Content> {
    if entry.kind == EntryKind::Dir {
        return Some(None);
    }
    let hash = parse(entry.blake3.as_deref())?;
    Some(Some((entry.size, *hash.as_bytes())))
}

/// An unknown or equal time counts as newer: nothing is replaced without a reason.
fn compare_times(saved: Option<OffsetDateTime>, existing: Option<OffsetDateTime>) -> ConflictKind {
    match (saved, existing) {
        (Some(saved), Some(existing)) if saved - existing > TIME_PRECISION => {
            ConflictKind::TargetOlder
        }
        _ => ConflictKind::TargetNewer,
    }
}
