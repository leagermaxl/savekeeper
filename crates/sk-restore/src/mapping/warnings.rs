//! Warnings that need only the manifest and the environment (SPEC-13 §4.2).

use std::collections::BTreeSet;

use sk_backup::{BackupManifest, BackupStatus};
use sk_core::env::{Environment, KnownFolder};
use sk_core::model::EnvironmentSnapshot;
use sk_core::privacy::REDACTED;
use sk_core::template::{PathTemplate, ResolveContext, Token};

use super::{drives, MappedFinding};
use crate::plan::{PlanStatus, PlanWarning, UnresolvedReason};

/// What to tell about the backup; `findings` are the mapped ones that may be restored.
pub(crate) fn warnings(
    manifest: &BackupManifest,
    env: &Environment,
    findings: &[MappedFinding],
) -> Vec<PlanWarning> {
    let mut out = Vec::new();
    if manifest.status != BackupStatus::Complete {
        out.push(PlanWarning::IncompleteBackup {
            status: manifest.status,
        });
    }
    let machine = &manifest.environment.machine_name;
    if machine.to_lowercase() != env.machine_name.to_lowercase() {
        out.push(PlanWarning::DifferentMachine {
            name: machine.clone(),
        });
    }
    out.extend(different_user(manifest, env));
    out.extend(onedrive(manifest, env, findings));
    let accounts: BTreeSet<_> = findings.iter().filter_map(|f| f.account.as_ref()).collect();
    out.extend(
        accounts
            .into_iter()
            .map(|change| PlanWarning::SteamAccountChanged {
                from: change.from.clone(),
                to: change.to.clone(),
            }),
    );
    let letters: BTreeSet<char> = findings.iter().filter_map(|f| f.drive).collect();
    out.extend(
        letters
            .into_iter()
            .filter(|letter| drives::changed(manifest, env, *letter))
            .map(|letter| PlanWarning::DifferentDriveLetter {
                letter,
                now: drives::moved(manifest, env, letter),
            }),
    );
    out
}

/// The backup has the name of the profile folder only if it is not the user name, which is
/// removed (SPEC-02 §6). Without it nothing can be said.
fn different_user(manifest: &BackupManifest, env: &Environment) -> Option<PlanWarning> {
    let home = manifest.environment.known_folders.get(&KnownFolder::Home)?;
    let (_, old) = home.as_str().rsplit_once('\\')?;
    let new = env.known_folder(KnownFolder::Home)?.file_name()?;
    let new = new.to_string_lossy();
    (!old.contains(REDACTED) && old.to_lowercase() != new.to_lowercase()).then(|| {
        PlanWarning::DifferentUser {
            old: old.to_owned(),
            new: new.into_owned(),
        }
    })
}

fn onedrive(
    manifest: &BackupManifest,
    env: &Environment,
    findings: &[MappedFinding],
) -> Option<PlanWarning> {
    let in_onedrive = |template: &PathTemplate| template.tokens().next() == Some(Token::OneDrive);
    let before = &manifest.environment.known_folders;
    let is_missing = PlanStatus::Unresolved {
        reason: UnresolvedReason::OneDriveMissing,
    };
    let is_set_up = PathTemplate::parse("{ONEDRIVE}")
        .is_ok_and(|root| !root.resolve(env, &ResolveContext::default()).is_empty());
    if !is_set_up {
        let was_used = before.values().any(in_onedrive)
            || findings.iter().any(|finding| finding.status == is_missing);
        return was_used.then_some(PlanWarning::OneDriveMissing);
    }
    // The same rules as for the manifest.
    let now = EnvironmentSnapshot::from_env(env).known_folders;
    let is_new = now.iter().any(|(folder, template)| {
        in_onedrive(template)
            && before
                .get(folder)
                .is_some_and(|before| !in_onedrive(before))
    });
    is_new.then_some(PlanWarning::OneDriveNew)
}
