//! Files that a restore does not try (SPEC-13 §4.6): the report names them too, because the user
//! has to know everything that is not there.

use std::collections::BTreeMap;

use sk_backup::EntryKind;
use sk_core::model::FindingId;

use super::files::{FilePhase, Stop};
use super::report::RestoreErrorCode;
use crate::plan::{FileAction, PlanStatus};

impl FilePhase<'_> {
    /// Counts the files of the findings that have no place or are blocked.
    pub(super) fn add_unplaced(&mut self) {
        let findings = self.plan.findings.iter().filter_map(|finding| {
            let code = match &finding.status {
                PlanStatus::Ready | PlanStatus::Corrupted => return None,
                PlanStatus::Unresolved { .. } => RestoreErrorCode::Unresolved,
                PlanStatus::Blocked { reason } => (*reason).into(),
            };
            Some((&finding.id, (code, 0)))
        });
        let mut findings: BTreeMap<&FindingId, (RestoreErrorCode, u64)> = findings.collect();
        // The plan has no list of their files.
        let entries = self.backup.manifest.entries.iter();
        for entry in entries.filter(|entry| entry.kind != EntryKind::Symlink) {
            if let Some((_, files)) = findings.get_mut(&entry.finding_id) {
                *files += 1;
            }
        }
        // One without files has nothing to restore, or is a registry key: these are listed by
        // the registry step.
        for (id, (code, files)) in findings.into_iter().filter(|(_, (_, files))| *files > 0) {
            self.outcome.add_not_tried(id, code, files);
        }
    }

    /// Counts the files that `stop` has kept from being restored.
    pub(super) fn add_unreached(&mut self, stop: &Stop) {
        let stopped = match stop {
            Stop::Cancelled => RestoreErrorCode::Cancelled,
            Stop::Backup(_) => RestoreErrorCode::BackupUnavailable,
            Stop::Journal(_) => RestoreErrorCode::JournalFailed,
        };
        let plan = self.plan;
        let findings = plan.findings.iter().filter(|finding| {
            let is_placed = matches!(finding.status, PlanStatus::Ready | PlanStatus::Corrupted);
            is_placed && finding.target_root.is_some()
        });
        for finding in findings {
            for planned in &finding.entries {
                if self.tried.contains(&planned.index) {
                    continue;
                }
                let code = match &planned.result {
                    Ok(step) => match step.action {
                        FileAction::Create | FileAction::Overwrite | FileAction::Rename(_) => {
                            stopped
                        }
                        // Nothing would have been written.
                        FileAction::Skip | FileAction::SkipIdentical => continue,
                    },
                    Err(problem) => (*problem).into(),
                };
                self.outcome.add_not_tried(&finding.id, code, 1);
            }
        }
    }
}
