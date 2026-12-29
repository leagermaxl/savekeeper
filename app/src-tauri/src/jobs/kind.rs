//! What jobs there are, and which may run together (SPEC-11 §4.1, SPEC-13 §4.7).

use serde::Serialize;
use specta::Type;

/// What a job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    /// Scan of the computer.
    Scan,
    /// Backup of the selection.
    Backup,
    /// Measuring a folder of the user.
    AddFolder,
    /// Download of the game database.
    Manifest,
    /// Opening a backup to restore it.
    RestoreOpen,
    /// Installing the programs of the open backup.
    RestorePrograms,
}

impl JobKind {
    /// Whether `new` is refused while this job is running.
    pub(super) fn blocks(self, new: Self) -> bool {
        // A restore changes what a scan and a backup read. The game database is not its concern.
        if self.is_restore() || new.is_restore() {
            return self != Self::Manifest && new != Self::Manifest;
        }
        match self {
            Self::Scan => matches!(new, Self::Scan | Self::AddFolder | Self::Manifest),
            Self::Backup => matches!(new, Self::Backup | Self::AddFolder),
            Self::AddFolder => matches!(new, Self::Scan | Self::Backup | Self::AddFolder),
            _ => new == self,
        }
    }

    /// Whether `new` stops this job and waits for its end. A scan reads and writes the same
    /// file as an update of the game database (SPEC-11 §4.16).
    pub(super) fn yields_to(self, new: Self) -> bool {
        self == Self::Manifest && new == Self::Scan
    }

    /// Whether it is a part of a restore.
    pub fn is_restore(self) -> bool {
        matches!(self, Self::RestoreOpen | Self::RestorePrograms)
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::Jobs;
    use super::*;
    use crate::error::CmdError;

    pub const KINDS: [JobKind; 6] = [
        JobKind::Scan,
        JobKind::Backup,
        JobKind::AddFolder,
        JobKind::Manifest,
        JobKind::RestoreOpen,
        JobKind::RestorePrograms,
    ];

    /// SPEC-11 §4.1: which job is refused while another one is running.
    #[test]
    fn busy() {
        use JobKind::{AddFolder, Backup, Manifest, RestoreOpen, RestorePrograms, Scan};
        // SPEC-13 §4.7: neither a scan nor a backup goes together with a restore.
        let restore = [RestoreOpen, RestorePrograms];
        let with_restore = |mut refused: Vec<JobKind>| {
            refused.extend(restore);
            refused
        };
        let all = with_restore(vec![Scan, Backup, AddFolder]);
        for (running, refused) in [
            (Scan, with_restore(vec![Scan, AddFolder, Manifest])),
            (Backup, with_restore(vec![Backup, AddFolder])),
            (AddFolder, all.clone()),
            (Manifest, vec![Manifest]),
            (RestoreOpen, all.clone()),
            (RestorePrograms, all),
        ] {
            for new in KINDS {
                let jobs = Jobs::default();
                jobs.begin(running, None).unwrap();
                let expected = if refused.contains(&new) {
                    Err(CmdError::new("busy"))
                } else {
                    Ok(())
                };
                assert_eq!(jobs.refuse(new), expected, "{new:?} during {running:?}");
                let answer = jobs.begin(new, None).map(|_| ());
                assert_eq!(answer, expected, "{new:?} during {running:?}");
            }
        }
    }
}
