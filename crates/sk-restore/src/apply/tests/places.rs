//! Where nothing may be written, volumes, and the folder for the old files.

use super::*;

fn windows_dir(pc: &Pc) -> PathBuf {
    let windows = pc.env.known_folder(KnownFolder::WinDir).unwrap();
    fs::create_dir_all(windows).unwrap();
    windows.to_path_buf()
}

/// After the plan a folder becomes a link to the Windows folder.
#[test]
fn a_new_link_does_not_lead_to_a_protected_place() {
    let mut pc = Pc::new();
    pc.save(ID, "sub/a.txt", "saved");
    pc.entry(ID, "dir", "sub/folder", "");
    let windows = windows_dir(&pc);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    fs::create_dir_all(pc.at("")).unwrap();
    link_folder(&pc.at("sub"), &windows);
    let report = Runner::new(&pc).run(&backup, &plan);
    assert_eq!(codes(&report), [Code::ProtectedLocation; 2]);
    assert_eq!(fs::read_dir(windows).unwrap().count(), 0);
}

/// The same while the files are being restored.
#[test]
fn a_link_made_during_the_restore_is_noticed() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(ID, "sub/b.txt", "saved");
    let windows = windows_dir(&pc);
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Skip)).unwrap();
    let link = |_: &Path, to: &Path| {
        if to.ends_with("a.txt") {
            link_folder(&pc.at("sub"), &windows);
        }
        Ok(())
    };
    let mut runner = Runner::new(&pc);
    runner.before_move = &link;
    let report = runner.run(&backup, &plan);
    assert_eq!(counts(&report), [1, 0, 0, 0, 0, 1]);
    assert_eq!(codes(&report), [Code::ProtectedLocation]);
    assert_eq!(fs::read_dir(windows).unwrap().count(), 0);
}

/// While a file is replaced, its folder is moved away and becomes a link to the Windows folder:
/// neither the new nor the old file gets there.
#[test]
fn a_link_made_during_a_replacement_is_noticed() {
    for link_at in 0..2 {
        let mut pc = Pc::new();
        pc.save(ID, "sub/a.txt", "saved");
        pc.put("sub/a.txt", "mine", Duration::ZERO);
        let windows = windows_dir(&pc);
        // Not a temporary file of this restore.
        fs::write(windows.join("a.txt.sk-tmp"), "system").unwrap();
        let backup = pc.open();
        let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
        let moves = Cell::new(0);
        let link = |_: &Path, _: &Path| {
            if moves.replace(moves.get() + 1) == link_at {
                fs::rename(pc.at("sub"), pc.at("moved")).unwrap();
                link_folder(&pc.at("sub"), &windows);
                // The move itself fails, as for a file that is held.
                return Err(io::Error::other("no"));
            }
            Ok(())
        };
        let mut runner = Runner::new(&pc);
        runner.before_move = &link;
        let report = runner.run(&backup, &plan);
        let names = fs::read_dir(&windows).unwrap();
        let names: Vec<_> = names.map(|item| item.unwrap().file_name()).collect();
        assert_eq!(names, ["a.txt.sk-tmp"], "{link_at}");
        assert_eq!(read(windows.join("a.txt.sk-tmp")), "system");
        let log = log(&pc, &report);
        if link_at == 0 {
            // The old file went away with its folder, nobody has touched it.
            assert_eq!(codes(&report), [Code::ProtectedLocation]);
            assert_eq!(read(pc.at("moved/a.txt")), "mine");
        } else {
            assert_eq!(codes(&report), [Code::OldFileMoved]);
            assert_eq!(log.records[0].status, JournalStatus::Pending);
            assert!(is_findable(&pc, "sub/a.txt", "mine", &log));
        }
    }
}

/// A link to a folder of the user is followed, and the journal has the real path.
#[test]
fn a_link_to_another_folder_is_followed() {
    let mut pc = Pc::new();
    pc.save(ID, "sub/a.txt", "saved");
    let other = pc.dir.path().join("other");
    fs::create_dir_all(&other).unwrap();
    fs::create_dir_all(pc.at("")).unwrap();
    link_folder(&pc.at("sub"), &other);
    let report = restore(&pc, S::Skip);
    assert_eq!(counts(&report), [1, 0, 0, 0, 0, 0]);
    assert_eq!(read(other.join("a.txt")), "saved");
    let log = log(&pc, &report);
    assert!(log.records[0].target.ends_with("other/a.txt"));
}

/// The backup is only read, also if a file belongs into its folder.
#[test]
fn nothing_gets_into_the_backup_or_the_journals() {
    for place in ["backup", "data/restores"] {
        let mut pc = Pc::new();
        pc.save(ID, "a.txt", "saved");
        let folder = place
            .split('/')
            .fold(pc.dir.path().to_path_buf(), |p, n| p.join(n));
        let backup = pc.open();
        let mut opts = options(S::Overwrite);
        opts.alt_roots.insert(id(ID), folder.clone());
        let plan = pc.try_plan(&backup, &opts).unwrap();
        let report = Runner::new(&pc).run(&backup, &plan);
        assert_eq!(codes(&report), [Code::ProtectedLocation], "{place}");
        assert!(!folder.join("a.txt").exists());
    }
}

/// Only the files of the full volume are not written.
#[test]
fn a_full_volume_is_left_alone() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(OTHER, "b.txt", "saved");
    pc.save(OTHER, "same.txt", "saved");
    pc.finding(OTHER, r"{DOCUMENTS}\Game");
    let mounted = pc.dir.path().join("mounted");
    fs::create_dir_all(&mounted).unwrap();
    fs::write(mounted.join("same.txt"), "saved").unwrap();
    let backup = pc.open();
    let mut opts = options(S::Skip);
    opts.alt_roots.insert(id(OTHER), mounted.clone());
    let mut plan = pc.try_plan(&backup, &opts).unwrap();
    plan.warnings.push(PlanWarning::InsufficientSpace {
        volume: pc.volume(&mounted).root,
        missing: 1,
    });
    let report = Runner::new(&pc).run(&backup, &plan);
    assert_eq!(counts(&report), [1, 0, 0, 0, 1, 1]);
    assert_eq!(codes(&report), [Code::InsufficientSpace]);
    assert_eq!(report.not_restored[0].finding_id, id(OTHER));
    assert!(!mounted.join("b.txt").exists());
}

/// Files of another volume are kept in its root, each volume has its own folder.
#[test]
fn old_files_stay_on_their_volume() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    pc.save(OTHER, "b.txt", "saved");
    pc.finding(OTHER, r"{DOCUMENTS}\Game");
    pc.put("a.txt", "mine", Duration::ZERO);
    // The real path, as Windows tells the root of a volume.
    let mounted = pc.dir.path().canonicalize().unwrap().join("mounted");
    fs::create_dir_all(&mounted).unwrap();
    fs::write(mounted.join("b.txt"), "mine").unwrap();
    let backup = pc.open();
    let mut opts = options(S::Overwrite);
    let root = super::super::old_files::plain(&mounted);
    opts.alt_roots.insert(id(OTHER), root);
    let plan = pc.try_plan(&backup, &opts).unwrap();
    let report = Runner::new(&pc).run(&backup, &plan);
    assert_eq!(counts(&report), [0, 2, 0, 0, 0, 0]);
    assert_eq!(report.restore_backup_dirs.len(), 2);
    let folder = fs::read_dir(mounted.join(OLD_FILES)).unwrap();
    assert_eq!(folder.count(), 1);
    let log = log(&pc, &report);
    let copies: Vec<&PathBuf> = log.records.iter().flat_map(|r| &r.backup_copy).collect();
    assert_eq!(copies.len(), 2);
    assert!(copies.iter().all(|copy| read(copy) == "mine"));
}

/// The folder for old files cannot be used: nothing is replaced.
#[test]
fn without_a_place_for_the_old_file_it_stays() {
    for is_link in [false, true] {
        let mut pc = Pc::new();
        pc.save(ID, "a.txt", "saved");
        pc.put("a.txt", "mine", Duration::ZERO);
        let home = pc.env.known_folder(KnownFolder::Home).unwrap();
        let elsewhere = pc.dir.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        match is_link {
            true => link_folder(&home.join(OLD_FILES), &elsewhere),
            false => fs::write(home.join(OLD_FILES), "a file").unwrap(),
        }
        let report = restore(&pc, S::Overwrite);
        assert_eq!(codes(&report), [Code::BackupCopyFailed]);
        assert_eq!(read(pc.at("a.txt")), "mine");
        assert_eq!(fs::read_dir(elsewhere).unwrap().count(), 0);
        // The report tells no names of folders.
        let message = &report.errors[0].message;
        assert!(!message.contains(&*home.to_string_lossy()), "{message}");
    }
}

/// Two restores in one second.
#[test]
fn every_restore_has_its_own_folder() {
    let mut pc = Pc::new();
    pc.save(ID, "a.txt", "saved");
    for content in ["mine", "mine again", "and again"] {
        pc.put("a.txt", content, Duration::ZERO);
        let report = restore(&pc, S::Overwrite);
        assert_eq!(counts(&report), [0, 1, 0, 0, 0, 0]);
        assert!(is_findable(&pc, "a.txt", content, &log(&pc, &report)));
    }
    let home = pc.env.known_folder(KnownFolder::Home).unwrap();
    assert_eq!(fs::read_dir(home.join(OLD_FILES)).unwrap().count(), 3);
}

/// A rollback could not tell a file restored there from the only copy of a file of the user, so
/// the plan and the restore refuse it.
#[test]
fn nothing_is_restored_into_the_folder_for_old_files() {
    for folder in [OLD_FILES, ".SaveKeeper-Restore-Backup"] {
        let mut pc = Pc::new();
        pc.save(ID, "a.txt", "saved");
        let backup = pc.open();
        let home = pc.env.known_folder(KnownFolder::Home).unwrap();
        let root = home.join(folder).join("20260101-000000");
        let mut opts = options(S::Overwrite);
        opts.alt_roots.insert(id(ID), root.clone());
        let plan = pc.try_plan(&backup, &opts).unwrap();
        let reason = crate::BlockReason::ProtectedLocation;
        assert_eq!(
            plan.findings[0].status,
            crate::PlanStatus::Blocked { reason }
        );
        Runner::new(&pc).run(&backup, &plan);
        assert!(!root.exists());
    }

    // After the plan the folder has become a link to it.
    let mut pc = Pc::new();
    pc.save(ID, "sub/a.txt", "saved");
    let backup = pc.open();
    let plan = pc.try_plan(&backup, &options(S::Overwrite)).unwrap();
    let home = pc.env.known_folder(KnownFolder::Home).unwrap();
    let old_files = home.join(OLD_FILES);
    fs::create_dir_all(&old_files).unwrap();
    fs::create_dir_all(pc.at("")).unwrap();
    link_folder(&pc.at("sub"), &old_files);
    let report = Runner::new(&pc).run(&backup, &plan);
    assert_eq!(codes(&report), [Code::ProtectedLocation]);
    assert_eq!(fs::read_dir(old_files).unwrap().count(), 0);
}
