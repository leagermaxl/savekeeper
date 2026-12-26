//! Options, folders and free space.

use super::*;
use FileAction::{Create, Skip};

#[test]
fn only_selected_findings_are_planned() {
    let mut pc = Pc::new();
    pc.finding(OTHER, r"{DOCUMENTS}\Other");
    pc.save(ID, "a", "saved");
    pc.save(OTHER, "a", "saved");
    // Entries of no finding.
    pc.entry("00000000deadbeef", "file", "a", "saved");
    let unknown = id("ffffffffffffffff");
    let mut opts = PlanOptions {
        selection: Some([id(OTHER), unknown.clone()].into()),
        ..Default::default()
    };
    opts.overrides
        .insert(unknown.clone(), ConflictStrategy::Overwrite);
    opts.overrides.insert(id(OTHER), ConflictStrategy::Rename);
    opts.alt_roots.insert(unknown, pc.at("x"));
    let plan = pc.plan_with(&opts);
    assert_eq!(plan.findings.len(), 1);
    assert_eq!(plan.findings[0].id, id(OTHER));
    assert_eq!(plan.findings[0].strategy, ConflictStrategy::Rename);
    assert_eq!(plan.totals.actions.create.files, 1);
    opts.selection = None;
    let plan = pc.plan_with(&opts);
    assert_eq!(plan.findings.len(), 2);
    assert_eq!(plan.findings[0].strategy, ConflictStrategy::Skip);
    assert_eq!(plan.totals.actions.create.files, 2);
}

#[test]
fn a_repeated_finding_counts_once() {
    let mut pc = Pc::new();
    pc.finding(ID, r"{DOCUMENTS}\Other");
    pc.save(ID, "a", "saved");
    let plan = pc.plan(ConflictStrategy::Skip);
    assert_eq!(plan.findings.len(), 1);
    assert_eq!(plan.findings[0].target_root, Some(pc.at("")));
    assert_eq!(plan.totals.actions.create.files, 1);
}

#[test]
fn findings_without_a_place_have_no_actions() {
    let mut pc = Pc::new();
    pc.manifest["findings"] = json!([]);
    pc.finding(ID, r"{ONEDRIVE}\Game");
    pc.finding(OTHER, r"{WINDIR}\Game");
    pc.save(ID, "a", "saved");
    pc.save(OTHER, "a", "saved");
    let plan = pc.plan(ConflictStrategy::Skip);
    let unresolved = PlanStatus::Unresolved {
        reason: UnresolvedReason::OneDriveMissing,
    };
    assert_eq!(plan.findings[0].status, unresolved);
    let blocked = PlanStatus::Blocked {
        reason: BlockReason::ProtectedLocation,
    };
    assert_eq!(plan.findings[1].status, blocked);
    assert_eq!(plan.totals, PlanTotals::default());
    // A chosen folder gives it a place.
    let mut opts = PlanOptions::default();
    opts.alt_roots.insert(id(ID), pc.at("chosen"));
    let plan = pc.plan_with(&opts);
    assert_eq!(actions(&plan), [Create]);
}

/// The rest of the finding goes back.
#[test]
fn single_files_can_be_blocked() {
    let mut pc = Pc::new();
    pc.save(ID, "a", "saved");
    pc.save(ID, "sub/b", "saved");
    let windows = pc.env.known_folder(sk_core::env::KnownFolder::WinDir);
    let windows = windows.unwrap().to_path_buf();
    fs::create_dir_all(&windows).unwrap();
    fs::create_dir_all(pc.at("")).unwrap();
    link_folder(&pc.at("sub"), &windows);
    let plan = pc.plan(ConflictStrategy::Overwrite);
    let finding = &plan.findings[0];
    assert_eq!(finding.status, PlanStatus::Ready);
    assert_eq!(finding.actions.create.files, 1);
    assert_eq!(finding.actions.failed, ActionCount { files: 1, bytes: 5 });
    let failed = FailedEntry {
        entry: format!("files/{ID}/sub/b"),
        problem: EntryProblem::Blocked(BlockReason::ProtectedLocation),
    };
    assert_eq!(finding.failed, [failed]);
}

/// A chosen folder on a drive that is not there blocks its finding. No drive is asked here:
/// the start of a relative path is as missing.
#[test]
fn a_drive_must_be_there() {
    let pc = Pc::new();
    let volume_of = |path: &Path| Ok(pc.volume(path));
    let mut folders = folders::Folders::new(&volume_of);
    assert!(folders.misses_drive(Path::new("no such folder/Saves")));
    assert!(!folders.misses_drive(&pc.at("new/folder")));
}

fn missing_space(plan: &RestorePlan) -> Vec<(PathBuf, u64)> {
    let warnings = plan.warnings.iter();
    let missing = warnings.filter_map(|warning| match warning {
        PlanWarning::InsufficientSpace { volume, missing } => Some((volume.clone(), *missing)),
        _ => None,
    });
    missing.collect()
}

/// A replaced file is kept, so it frees nothing; what is not written needs nothing.
#[test]
fn space_is_counted_for_what_is_written() {
    let mut pc = Pc::new();
    pc.save(ID, "new", &"n".repeat(5000));
    pc.save(ID, "replaced", &"r".repeat(4096));
    pc.save(ID, "same", "saved");
    pc.put("replaced", &"o".repeat(9000), Duration::days(1));
    pc.put("same", "saved", Duration::ZERO);
    for (strategy, needed) in [
        (ConflictStrategy::Skip, 8192),
        (ConflictStrategy::Overwrite, 12288),
        (ConflictStrategy::Rename, 12288),
    ] {
        pc.free = needed;
        assert_eq!(missing_space(&pc.plan(strategy)), []);
        pc.free = needed - 1;
        let missing = missing_space(&pc.plan(strategy));
        assert_eq!(missing, [(PathBuf::from("/"), 1)], "{strategy:?}");
    }
}

/// A volume mounted in a folder has its own space.
#[test]
fn space_is_counted_for_every_volume() {
    let mut pc = Pc::new();
    pc.save(ID, "a", &"n".repeat(4096));
    pc.save(ID, "disk/x/b", &"n".repeat(8192));
    let mounted = pc.dir.path().join("mounted");
    fs::create_dir(&mounted).unwrap();
    fs::create_dir_all(pc.at("")).unwrap();
    link_folder(&pc.at("disk"), &mounted);
    pc.free = 4000;
    let missing = missing_space(&pc.plan(ConflictStrategy::Skip));
    assert_eq!(missing.len(), 2);
    assert_eq!(missing[0], (PathBuf::from("/"), 96));
    assert!(missing[1].0.ends_with("mounted"));
    assert_eq!(missing[1].1, 4192);
    // Only drives and links are asked, not every folder.
    assert_eq!(pc.asked.borrow().len(), 2);
}

#[test]
fn unknown_space_is_no_warning() {
    let mut pc = Pc::new();
    pc.save(ID, "a", "saved");
    pc.manifest["entries"][0]["size"] = json!(u64::MAX);
    let backup = pc.open();
    let unknown = |_: &Path| Err(io::ErrorKind::PermissionDenied.into());
    let plan = build::plan(&backup, &pc.env, &PlanOptions::default(), &unknown).unwrap();
    assert_eq!(missing_space(&plan), []);
    assert_eq!(actions(&plan), [Create]);
    // The real query, and a size that no disk has.
    let plan = super::plan(&backup, &pc.env, &PlanOptions::default()).unwrap();
    assert_eq!(missing_space(&plan).len(), usize::from(cfg!(windows)));
}

/// A link that leads nowhere is no folder.
#[test]
fn a_dead_link_in_the_place_of_a_folder() {
    let mut pc = Pc::new();
    pc.save(ID, "sub/a", "saved");
    fs::create_dir_all(pc.at("")).unwrap();
    let target = pc.dir.path().join("gone");
    fs::create_dir(&target).unwrap();
    link_folder(&pc.at("sub"), &target);
    fs::rename(&target, pc.dir.path().join("moved")).unwrap();
    assert_eq!(actions(&pc.plan(ConflictStrategy::Overwrite)), [Skip]);
}
