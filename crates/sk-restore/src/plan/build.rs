//! Builds the plan (SPEC-13 §4.1, T-13-03).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::PathBuf;

use sk_backup::{EntryKind, ManifestEntry, ManifestFinding, ManifestTarget};
use sk_core::env::Environment;
use sk_core::model::FindingId;
use sk_core::registry::SystemRegistry;

use super::claims::{key, restored_name, Claims, Key};
use super::decide::{content, Decision};
use super::folders::{examine, Existing, Folder, FolderState, Folders, Listing, VolumeOf};
use super::hash::{parse, Hasher};
use super::types::{
    ConflictStrategy, EntryProblem, FailedEntry, FileAction, PlanOptions, PlanTotals, PlannedEntry,
    PlannedFinding, RestorePlan, Step,
};
use super::verify::{verify, Damage};
use super::{registry, system, BlockReason, PlanStatus, PlanWarning};
use crate::mapping::{self, LocalDisk, MappedFinding, Mapper};
use crate::{OpenedBackup, RestoreError};

/// Names that are tried for a renamed file.
pub(crate) const MAX_NAMES: u32 = 1000;

/// An entry with its place.
struct Located {
    index: usize,
    target: PathBuf,
    key: Key,
}

/// A finding with the places of its entries.
struct Draft<'a> {
    finding: &'a ManifestFinding,
    mapped: MappedFinding,
    strategy: ConflictStrategy,
    located: Vec<Located>,
    links: u64,
    planned: Vec<PlannedEntry>,
}

/// An entry that gets another name after all others have their places.
struct Renamed {
    /// Index of the draft.
    draft: usize,
    place: Located,
    decision: Decision,
}

pub(super) fn plan(
    backup: &OpenedBackup,
    env: &Environment,
    opts: &PlanOptions,
    volume_of: VolumeOf<'_>,
) -> Result<RestorePlan, RestoreError> {
    let manifest = &backup.manifest;
    let is_selected = |id: &FindingId| opts.selection.as_ref().is_none_or(|s| s.contains(id));
    let mut ids = BTreeSet::new();
    // Only a forged manifest has two findings with one identifier: the first one counts.
    let selected: Vec<&ManifestFinding> = manifest
        .findings
        .iter()
        .filter(|finding| is_selected(&finding.id) && ids.insert(&finding.id))
        .collect();
    let mut hasher = Hasher::new(&opts.cancel);
    let damage = if opts.verify_hashes {
        verify(backup, &ids, &mut hasher)?
    } else {
        Damage::default()
    };

    let mut planner = Planner {
        backup,
        mapper: Mapper::new(manifest, env, &opts.alt_roots, &LocalDisk),
        folders: Folders::new(volume_of),
        claims: Claims::default(),
        hasher,
        renamed: Vec::new(),
    };
    let mut drafts = planner.locate(&selected, opts, &damage)?;
    for (index, draft) in drafts.iter_mut().enumerate() {
        planner.decide(index, draft)?;
    }
    planner.rename(&mut drafts)?;

    let mapped: Vec<MappedFinding> = drafts.iter().map(|draft| draft.mapped.clone()).collect();
    let mut plan = RestorePlan {
        findings: Vec::with_capacity(drafts.len()),
        programs: None,
        wifi: Vec::new(),
        drivers: None,
        unsaved: Vec::new(),
        totals: PlanTotals::default(),
        warnings: mapping::warnings(manifest, env, &mapped),
    };
    let mut starting = Vec::new();
    for draft in drafts {
        let saved = draft.finding;
        let mut finding = planner.finish(draft, &damage);
        if let Some(checked) = registry::check(backup, saved, &SystemRegistry, &opts.cancel)? {
            if checked.starts_programs {
                starting.push(finding.id.clone());
            }
            finding.registry = Some(checked.planned);
            finding.status = checked.status.unwrap_or(finding.status);
        }
        plan.totals.findings += u64::from(finding.actions.written().files > 0);
        plan.totals.actions.merge(&finding.actions);
        plan.findings.push(finding);
    }
    system::add_exports(&mut plan, backup, env, &ids, &opts.cancel)?;
    let to_write = plan.findings.iter().zip(&selected).filter(|(plan, saved)| {
        let is_registry = matches!(saved.target, ManifestTarget::Registry { .. });
        plan.actions.written().files > 0
            || (is_registry && saved.archive_path.is_some() && plan.status == PlanStatus::Ready)
    });
    let running = system::running_apps(env, to_write.map(|(_, saved)| *saved));
    plan.warnings.extend(running);
    if !starting.is_empty() {
        let findings = starting;
        plan.warnings.push(PlanWarning::StartsPrograms { findings });
    }
    plan.warnings.extend(planner.folders.insufficient_space());
    Ok(plan)
}

struct Planner<'a> {
    backup: &'a OpenedBackup,
    mapper: Mapper<'a>,
    folders: Folders<'a>,
    claims: Claims,
    hasher: Hasher<'a>,
    renamed: Vec<Renamed>,
}

impl<'a> Planner<'a> {
    fn entry(&self, index: usize) -> &'a ManifestEntry {
        &self.backup.manifest.entries[index]
    }

    /// Finds the places of all entries.
    fn locate(
        &mut self,
        selected: &[&'a ManifestFinding],
        opts: &PlanOptions,
        damage: &Damage,
    ) -> Result<Vec<Draft<'a>>, RestoreError> {
        let mut drafts = Vec::with_capacity(selected.len());
        let mut by_id = BTreeMap::new();
        for finding in selected {
            let mut mapped = self.mapper.finding(finding);
            let root = mapped.target_root.as_deref();
            if mapped.status == PlanStatus::Ready
                && root.is_some_and(|root| self.folders.misses_drive(root))
            {
                // A chosen folder on a drive that is not there.
                mapped.status = PlanStatus::Blocked {
                    reason: BlockReason::InvalidPath,
                };
            }
            by_id.insert(&finding.id, drafts.len());
            let strategy = opts.overrides.get(&finding.id);
            drafts.push(Draft {
                finding,
                mapped,
                strategy: strategy.copied().unwrap_or(opts.default_strategy),
                located: Vec::new(),
                links: 0,
                planned: Vec::new(),
            });
        }
        for (index, entry) in self.backup.manifest.entries.iter().enumerate() {
            self.hasher.check_cancel()?;
            let draft = by_id.get(&entry.finding_id).copied();
            let Some(draft) = draft.and_then(|draft| drafts.get_mut(draft)) else {
                continue;
            };
            if let Some(problem) = damage.entries.get(&index) {
                draft.planned.push(PlannedEntry {
                    index,
                    result: Err(*problem),
                });
                continue;
            }
            let Some(root) = &draft.mapped.target_root else {
                continue;
            };
            if draft.mapped.status != PlanStatus::Ready {
                continue;
            }
            if entry.kind == EntryKind::Symlink {
                draft.links += 1;
                continue;
            }
            match self.mapper.entry(root, entry) {
                Ok(target) => {
                    let real = self.mapper.real(&target);
                    let key = key(&real);
                    self.claims.add(&real, key, entry.kind == EntryKind::Dir);
                    draft.located.push(Located { index, target, key });
                }
                Err(reason) => draft.planned.push(PlannedEntry {
                    index,
                    result: Err(EntryProblem::Blocked(reason)),
                }),
            }
        }
        Ok(drafts)
    }

    /// Decides on the entries of a finding, folder by folder.
    fn decide(&mut self, index: usize, draft: &mut Draft<'a>) -> Result<(), RestoreError> {
        let mut located = std::mem::take(&mut draft.located);
        located.sort_by(|a, b| a.target.parent().cmp(&b.target.parent()));
        let mut rest = located.into_iter().peekable();
        while let Some(first) = rest.next() {
            self.hasher.check_cancel()?;
            let parent = first.target.parent().unwrap_or(&first.target).to_path_buf();
            let mut places = vec![first];
            while let Some(next) = rest.next_if(|next| next.target.parent() == Some(&*parent)) {
                places.push(next);
            }
            let folder = self.folders.get(&parent);
            let listing = (folder.state == FolderState::Exists).then(|| {
                let names = places.iter();
                Listing::new(
                    &parent,
                    names.map(|place| place.target.file_name().unwrap_or(OsStr::new(""))),
                )
            });
            for place in places {
                self.hasher.check_cancel()?;
                let entry = self.entry(place.index);
                let decision =
                    self.decide_entry(entry, &place, folder, listing.as_ref(), draft.strategy)?;
                match decision.step() {
                    Some(step) => {
                        let is_written =
                            matches!(step.action, FileAction::Create | FileAction::Overwrite);
                        if is_written {
                            self.folders.add_file(folder, entry.size);
                        }
                        if is_written || step.action == FileAction::SkipIdentical {
                            self.claims.write(place.key, place.index);
                        }
                        draft.planned.push(PlannedEntry {
                            index: place.index,
                            result: Ok(step),
                        });
                    }
                    None => self.renamed.push(Renamed {
                        draft: index,
                        place,
                        decision,
                    }),
                }
            }
        }
        Ok(())
    }

    fn decide_entry(
        &mut self,
        entry: &ManifestEntry,
        place: &Located,
        folder: Folder,
        listing: Option<&Listing>,
        strategy: ConflictStrategy,
    ) -> Result<Decision, RestoreError> {
        if folder.state == FolderState::Impossible {
            return Ok(Decision::no_folder());
        }
        if let Some(other) = self.claims.writer(place.key) {
            return Ok(Decision::keep_both(entry, Some(self.entry(other))));
        }
        let mut existing = match listing {
            Some(listing) => listing.get(&place.target),
            None => Existing::Missing,
        };
        if entry.kind == EntryKind::Dir {
            return Ok(Decision::dir(existing, strategy));
        }
        // A listing may be outdated: a file that is open, or has several names.
        if matches!(existing, Existing::File { size, .. } if size != Some(entry.size)) {
            existing = examine(&place.target);
        }
        Ok(match existing {
            Existing::Missing if self.claims.is_folder(place.key) => {
                Decision::keep_both(entry, None)
            }
            Existing::Missing => Decision::Create,
            Existing::Folder | Existing::Link { .. } => Decision::mismatch(strategy),
            Existing::File { size, mtime } if size == Some(entry.size) => {
                let compared = self.hasher.compare(
                    &self.backup.hashes,
                    &place.target,
                    place.key,
                    entry.size,
                    parse(entry.blake3.as_deref()),
                )?;
                match compared {
                    Some(compared) if compared.same => Decision::identical(compared.mtime),
                    Some(compared) => Decision::different(entry, compared.mtime, strategy),
                    None => Decision::different(entry, mtime, strategy),
                }
            }
            Existing::File { mtime, .. } => Decision::different(entry, mtime, strategy),
        })
    }

    /// Finds free names, now that the places of all other files are known.
    fn rename(&mut self, drafts: &mut [Draft<'a>]) -> Result<(), RestoreError> {
        for renamed in std::mem::take(&mut self.renamed) {
            self.hasher.check_cancel()?;
            let entry = self.entry(renamed.place.index);
            let key = renamed.place.key;
            let saved = content(entry);
            let writer = self.claims.writer(key).map(|other| self.entry(other));
            // The same content gets there, or is kept beside it, for another entry.
            let is_kept = saved.is_some_and(|saved| {
                self.claims.is_beside(key, saved)
                    || writer.is_some_and(|other| content(other) == Some(saved))
            });
            let result = if is_kept {
                Ok(FileAction::SkipIdentical)
            } else {
                self.free_name(entry, &renamed.place)?
            };
            if let (Some(saved), Ok(FileAction::Rename(_) | FileAction::SkipIdentical)) =
                (saved, &result)
            {
                self.claims.put_beside(key, saved);
            }
            if let (Ok(FileAction::Rename(_)), Some(parent)) =
                (&result, renamed.place.target.parent())
            {
                let folder = self.folders.get(parent);
                self.folders.add_file(folder, entry.size);
            }
            if let Some(draft) = drafts.get_mut(renamed.draft) {
                draft.planned.push(PlannedEntry {
                    index: renamed.place.index,
                    result: result.map(|action| Step {
                        action,
                        conflict: renamed.decision.conflict(),
                    }),
                });
            }
        }
        Ok(())
    }

    /// The outer error is only the cancellation.
    fn free_name(
        &mut self,
        entry: &ManifestEntry,
        place: &Located,
    ) -> Result<Result<FileAction, EntryProblem>, RestoreError> {
        let is_dir = entry.kind == EntryKind::Dir;
        let (Some(parent), Some(name)) = (place.target.parent(), place.target.file_name()) else {
            return Ok(Ok(FileAction::Skip));
        };
        for _ in 0..MAX_NAMES {
            self.hasher.check_cancel()?;
            let number = self.claims.next_number(place.key);
            let path = parent.join(restored_name(name, number, is_dir));
            if let Err(reason) = self.mapper.check_file(&path) {
                return Ok(Err(EntryProblem::Blocked(reason)));
            }
            let key = key(&self.mapper.real(&path));
            // An existing file does not count as a copy if this plan may replace it.
            if self.claims.is_taken(key) {
                continue;
            }
            match examine(&path) {
                Existing::Missing => {
                    self.claims.take_name(key);
                    return Ok(Ok(FileAction::Rename(path)));
                }
                // The folder cannot be examined, so no name is known to be free.
                Existing::File { size: None, .. } => break,
                // From an earlier restore: one more copy is of no use.
                Existing::Folder if is_dir => return Ok(Ok(FileAction::SkipIdentical)),
                Existing::File { size, .. } if !is_dir && size == Some(entry.size) => {
                    let hash = parse(entry.blake3.as_deref());
                    let hashes = &self.backup.hashes;
                    let compared = self.hasher.compare(hashes, &path, key, entry.size, hash)?;
                    if compared.is_some_and(|compared| compared.same) {
                        return Ok(Ok(FileAction::SkipIdentical));
                    }
                }
                _ => {}
            }
        }
        Ok(Ok(FileAction::Skip))
    }

    fn finish(&self, mut draft: Draft<'a>, damage: &Damage) -> PlannedFinding {
        draft.planned.sort_by_key(|planned| planned.index);
        let finding = draft.finding;
        let is_damaged = damage.findings.contains(&finding.id);
        let mut planned = PlannedFinding {
            id: finding.id.clone(),
            title: finding.title.clone(),
            category: finding.category,
            status: match draft.mapped.status {
                PlanStatus::Ready if is_damaged => PlanStatus::Corrupted,
                status => status,
            },
            target_root: draft.mapped.target_root,
            suggested_root: draft.mapped.suggested_root,
            registry: None,
            strategy: draft.strategy,
            actions: Default::default(),
            conflicts: Vec::new(),
            failed: Vec::new(),
            entries: draft.planned,
        };
        planned.actions.links = draft.links;
        for done in &planned.entries {
            let entry = self.entry(done.index);
            planned.actions.add(&done.result, entry.size);
            if let Err(problem) = done.result {
                if planned.failed.len() < PlannedFinding::SHOWN {
                    planned.failed.push(FailedEntry {
                        entry: entry.archive_path.clone(),
                        problem,
                    });
                }
            }
        }
        let conflicts = planned.all_conflicts(&self.backup.manifest.entries);
        planned.conflicts = conflicts.take(PlannedFinding::SHOWN).collect();
        planned
    }
}
