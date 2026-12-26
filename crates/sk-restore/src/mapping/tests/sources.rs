//! Differences between the computers: drives, OneDrive, Steam, names.

use super::*;

pub(super) fn launcher(id: &str, root: Option<PathBuf>, users: &[&str]) -> LauncherInfo {
    LauncherInfo {
        id: id.to_owned(),
        root,
        user_ids: users
            .iter()
            .map(|id| StoreUser {
                id: (*id).to_owned(),
                alt_id: Some(format!("7656{id}")),
                name: None,
            })
            .collect(),
        games: Vec::new(),
    }
}

pub(super) fn game(id: &str, install_dir: PathBuf) -> InstalledGame {
    InstalledGame {
        store_game_id: id.to_owned(),
        name: "Game".to_owned(),
        install_dir,
        size_bytes: None,
        manifest_key: None,
    }
}

fn with_steam(users: &[&str]) -> Environment {
    let mut env = env();
    let root = at(ROOT, "Steam");
    env.launchers.push(launcher("steam", Some(root), users));
    env
}

fn all_warnings(manifest: &BackupManifest, env: &Environment) -> Vec<PlanWarning> {
    warnings(manifest, env, &map_all(manifest, env, &FakeDisk::default()))
}

#[test]
fn the_same_computer_has_no_warnings() {
    let mut env = with_steam(&["7"]);
    env.drives.push(drive('D', DriveKind::Fixed, Some(5)));
    let findings = [r"{DRIVE:D}\x", r"{DRIVE:C}\x", r"{STEAM}\userdata\7\1"];
    let findings = findings.map(|root| finding(ID, set(root))).to_vec();
    assert_eq!(all_warnings(&manifest_of(&env, findings), &env), []);
}

#[test]
fn another_computer_and_user() {
    let mut old = env();
    old.machine_name = "OLD-PC".to_owned();
    let mut manifest = manifest_of(&old, Vec::new());
    manifest.status = BackupStatus::VerifyFailed;
    let mut expected = vec![
        PlanWarning::IncompleteBackup {
            status: BackupStatus::VerifyFailed,
        },
        PlanWarning::DifferentMachine {
            name: "OLD-PC".to_owned(),
        },
    ];
    // The user name is not in the backup.
    let mut env = env();
    let new_home = at(ROOT, "Users/new");
    env.known_folders.insert(KnownFolder::Home, new_home);
    assert_eq!(all_warnings(&manifest, &env), expected);

    // The folder has another name than the user.
    old.known_folders
        .insert(KnownFolder::Home, at(ROOT, "Users/old folder"));
    manifest.environment = sk_core::model::EnvironmentSnapshot::from_env(&old);
    expected.push(PlanWarning::DifferentUser {
        old: "old folder".to_owned(),
        new: "new".to_owned(),
    });
    assert_eq!(all_warnings(&manifest, &env), expected);
}

#[test]
fn onedrive_is_gone() {
    let mut old = env();
    old.cloud_roots.push(CloudRoot {
        provider: CloudProvider::OneDrive,
        path: home("OneDrive"),
    });
    old.known_folders
        .insert(KnownFolder::Documents, home("OneDrive/Документы"));
    old.known_folders
        .insert(KnownFolder::Pictures, home("OneDrive/Pictures"));
    let cases = [
        (r"{DOCUMENTS}\Game", Some("Documents/Game"), None),
        (r"{ONEDRIVE}\Work\x", None, Some("Documents/Work/x")),
        (r"{ONEDRIVE}\документы\x", None, Some("Documents/x")),
        (r"{ONEDRIVE}\Pictures", None, Some("Pictures")),
        ("{ONEDRIVE}", None, Some("Documents/OneDrive")),
    ];
    let findings = cases.map(|(root, ..)| finding(ID, set(root))).to_vec();
    let manifest = manifest_of(&old, findings);
    let env = env();
    let mapped = map_all(&manifest, &env, &FakeDisk::default());
    for (mapped, (root, target, suggested)) in mapped.iter().zip(cases) {
        assert_eq!(mapped.target_root, target.map(home), "{root}");
        assert_eq!(mapped.suggested_root, suggested.map(home), "{root}");
    }
    assert_eq!(
        warnings(&manifest, &env, &mapped),
        [PlanWarning::OneDriveMissing]
    );
    // The other way round, and with OneDrive on both sides.
    let manifest = manifest_of(&env, Vec::new());
    assert_eq!(all_warnings(&manifest, &old), [PlanWarning::OneDriveNew]);
    assert_eq!(all_warnings(&manifest_of(&old, Vec::new()), &old), []);
}

#[test]
fn drives_have_other_letters() {
    let mut old = env();
    old.drives.push(drive('D', DriveKind::Fixed, Some(5)));
    let findings = || {
        vec![
            finding(ID, set(r"{DRIVE:D}\x")),
            finding(OTHER, set("{HOME}")),
        ]
    };
    let manifest = manifest_of(&old, findings());
    let warning = |now| vec![PlanWarning::DifferentDriveLetter { letter: 'D', now }];
    let run = |drives: &[DriveInfo]| {
        let mut env = env();
        env.drives.extend_from_slice(drives);
        let mapped = map_all(&manifest, &env, &FakeDisk::default());
        let warnings = warnings(&manifest, &env, &mapped);
        (
            mapped[0].status.clone(),
            mapped[0].suggested_root.clone(),
            warnings,
        )
    };
    let missing = unresolved(UnresolvedReason::DriveMissing { letter: 'D' });
    let on_e = Some(at(r"E:\", "x"));
    let same = drive('E', DriveKind::Removable, Some(5));
    let other = drive('D', DriveKind::Fixed, Some(6));
    assert_eq!(run(&[]), (missing.clone(), None, warning(None)));
    assert_eq!(
        run(std::slice::from_ref(&same)),
        (missing, on_e.clone(), warning(Some('E')))
    );
    assert_eq!(
        run(std::slice::from_ref(&other)),
        (PlanStatus::Ready, None, warning(None))
    );
    assert_eq!(
        run(&[other.clone(), same.clone()]),
        (PlanStatus::Ready, on_e, warning(Some('E')))
    );
    let copy = drive('F', DriveKind::Fixed, Some(5));
    assert_eq!(run(&[other, same, copy]).1, None);
    // A new label of the same volume.
    let renamed = DriveInfo {
        label: Some("New".to_owned()),
        ..drive('D', DriveKind::Fixed, Some(5))
    };
    assert_eq!(run(&[renamed]), (PlanStatus::Ready, None, Vec::new()));
}

/// Installing Windows formats its volume, so the serial number says nothing there.
#[test]
fn a_new_system_drive_is_no_other_drive() {
    let old = Environment::fake(Path::new(r"C:\"));
    let manifest = manifest_of(&old, vec![finding(ID, set(r"{DRIVE:C}\Games"))]);
    let mut env = old.clone();
    env.drives[0].volume_serial = Some(1);
    assert_eq!(all_warnings(&manifest, &env), []);
    // Windows is on another drive now.
    let windows = at(r"D:\", "Windows");
    env.known_folders.insert(KnownFolder::WinDir, windows);
    let expected = PlanWarning::DifferentDriveLetter {
        letter: 'C',
        now: None,
    };
    assert_eq!(all_warnings(&manifest, &env), [expected]);
}

#[test]
fn steam_accounts() {
    let recent = r#""users" { "765622" { "MostRecent" "0" } "765633" { "MostRecent" "1" } }"#;
    // Accounts in the backup, accounts here, folders that the files get.
    let cases: [(&[&str], &[&str], &[&str]); 11] = [
        (&["11"], &["11", "33"], &["11"]),
        (&["11"], &["22"], &["22"]),
        (&["11"], &["22", "33"], &["33"]),
        (&["11"], &["44", "55"], &["44"]),
        (&["11"], &[], &["11"]),
        // `0` is no account.
        (&["11"], &["0"], &["11"]),
        (&["11"], &["0", "22"], &["22"]),
        (&["11"], &["0", "22", "33"], &["33"]),
        (&["11", "12"], &["0", "11"], &["11", "12"]),
        // Nothing is mixed.
        (&["11", "12"], &["22", "33"], &["11", "12"]),
        (&["11", "33"], &["22", "33"], &["11", "33"]),
    ];
    for (saved, here, expected) in cases {
        let env = with_steam(here);
        let findings = saved.iter().map(|id| {
            let root = format!(r"{{STEAM}}\userdata\{id}\100\remote");
            finding(ID, set(&root))
        });
        let manifest = manifest_of(&env, findings.collect());
        let disk = FakeDisk {
            text: Some(recent.to_owned()),
            ..FakeDisk::default()
        };
        let mapped = map_all(&manifest, &env, &disk);
        let targets: Vec<PathBuf> = mapped
            .iter()
            .filter_map(|f| f.target_root.clone())
            .collect();
        let expected_paths: Vec<PathBuf> = expected
            .iter()
            .map(|id| at(ROOT, &format!("Steam/userdata/{id}/100/remote")))
            .collect();
        assert_eq!(targets, expected_paths, "{saved:?} {here:?}");
        let changed = (saved != expected).then(|| PlanWarning::SteamAccountChanged {
            from: saved[0].to_owned(),
            to: expected[0].to_owned(),
        });
        let changed: Vec<PlanWarning> = changed.into_iter().collect();
        assert_eq!(warnings(&manifest, &env, &mapped), changed);
    }
}

#[test]
fn games_are_where_they_are_installed() {
    let mut env = with_steam(&[]);
    let place = at(r"E:\", "Lib/steamapps/common/Game Dir");
    env.launchers[0].games.push(game("100", place.clone()));
    let run = |root: &str, app: Value| {
        let mut finding = finding(ID, set(root));
        finding["app"] = app;
        let manifest = manifest_of(&env, vec![finding]);
        let mapped = map_all(&manifest, &env, &FakeDisk::default()).remove(0);
        let warnings = warnings(&manifest, &env, std::slice::from_ref(&mapped));
        assert_eq!(warnings.len(), usize::from(mapped.drive.is_some()));
        mapped
    };
    let installed = || game_app(json!({ "ludusavi": "Game", "steam": "100" }));
    for root in [
        r"{GAME_DIR}\Saves\1",
        r"{STEAM}\steamapps\common\Old\Saves\1",
        r"{DRIVE:D}\Lib\SteamApps\common\Old\Saves\1",
    ] {
        let mapped = run(root, installed());
        assert_eq!(mapped.status, PlanStatus::Ready, "{root}");
        assert_eq!(mapped.target_root, Some(at(&place, "Saves/1")), "{root}");
    }
    let mapped = run(r"{APPDATA}\{GAME_DIR_NAME}\{STORE_GAME_ID}", installed());
    let expected = home("AppData/Roaming/Game Dir/100");
    assert_eq!(mapped.target_root, Some(expected));

    let other = || game_app(json!({ "steam": "5" }));
    let missing = unresolved(UnresolvedReason::ProgramMissing {
        app: "Game".to_owned(),
    });
    for root in [r"{GAME_DIR}\Saves", r"{DRIVE:D}\steamapps\common\Old"] {
        assert_eq!(run(root, other()).status, missing, "{root}");
    }
    // Steam uses this folder when the game gets installed.
    let mapped = run(r"{STEAM}\steamapps\common\Old", other());
    let expected = at(ROOT, "Steam/steamapps/common/Old");
    assert_eq!(mapped.target_root, Some(expected));
}

#[test]
fn store_packages_have_their_publisher() {
    let mut env = env();
    env.store_packages = vec!["A.B_8wekyb3d8bbwe".to_owned()];
    let mapped = map(set(r"{PACKAGE:a.b}\LocalState"), &env);
    let expected = home("AppData/Local/Packages/A.B_8wekyb3d8bbwe/LocalState");
    assert_eq!(mapped.target_root, Some(expected));
}
