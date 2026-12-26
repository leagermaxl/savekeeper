//! Windows and Program Files, whatever way a path leads there.

use super::*;

/// An environment on `C:`, also on Linux: `{DRIVE:C}` needs the same root.
fn on_c() -> Environment {
    Environment::fake(Path::new(r"C:\"))
}

#[test]
fn system_folders_are_blocked() {
    let mut env = on_c();
    let roots = [
        (r"{WINDIR}\Fonts", true),
        ("{WINDIR}", true),
        (r"{DRIVE:C}\wINDOWS\System32", true),
        (r"{PROGRAMFILES}\App", false),
        (r"{PROGRAMFILES_X86}\App", false),
        (r"{DRIVE:C}\program files\App", false),
    ];
    for elevated in [false, true] {
        env.is_elevated = elevated;
        for (root, always) in roots {
            let mapped = map(set(root), &env);
            let expected = if always || !elevated {
                blocked()
            } else {
                PlanStatus::Ready
            };
            assert_eq!(mapped.status, expected, "{root}");
            assert!(mapped.target_root.is_some());
        }
    }
    env.is_elevated = false;
    for root in [r"{DRIVE:C}\Windows Old", "{DRIVE:C}", r"{PROGRAMDATA}\App"] {
        assert_eq!(map(set(root), &env).status, PlanStatus::Ready, "{root}");
    }
}

#[test]
fn files_are_checked_too() {
    let env = on_c();
    let disk = FakeDisk {
        links: vec![
            (at(r"C:\", "PROGRA~1"), at(r"C:\", "Program Files")),
            (at(r"C:\", "link"), at(r"C:\", "Windows")),
        ],
        ..FakeDisk::default()
    };
    let manifest = manifest_of(&env, vec![finding(ID, set("{DRIVE:C}"))]);
    let alt = BTreeMap::new();
    let mut mapper = Mapper::new(&manifest, &env, &alt, &disk);
    let root = mapper.finding(&manifest.findings[0]).target_root.unwrap();
    let protected = Err(BlockReason::ProtectedLocation);
    for (path, original) in [
        ("WINDOWS/System32/x.dll", None),
        ("windows", None),
        ("Windows.~sk/x.dll", Some("Windows./x.dll")),
        ("Windows ~sk/x.dll", Some("Windows /x.dll")),
        ("PROGRA~1/App/x.dll", None),
        ("link/x.dll", None),
    ] {
        assert_eq!(
            mapper.entry(&root, &entry(path, original)),
            protected,
            "{path}"
        );
    }
    assert!(mapper.entry(&root, &entry("Games/Windows/x", None)).is_ok());

    let long = vec!["x".repeat(200); 200].join("/");
    let long = mapper.entry(&root, &entry(&long, None));
    assert_eq!(long, Err(BlockReason::InvalidPath));
}

/// Steam and its games are usually in Program Files, and every user may write there.
#[test]
fn launchers_and_games_are_open() {
    let mut env = on_c();
    let steam = at(r"C:\", "Program Files (x86)/Steam");
    env.launchers
        .push(sources::launcher("steam", Some(steam), &[]));
    let game = at(r"C:\", "Program Files/Epic Games/Game");
    let mut epic = sources::launcher("epic", None, &[]);
    epic.games.push(sources::game("e1", game));
    env.launchers.push(epic);
    for root in [
        r"{STEAM}\userdata\7\1",
        r"{PROGRAMFILES}\Epic Games\Game\Saves",
    ] {
        assert_eq!(map(set(root), &env).status, PlanStatus::Ready, "{root}");
    }
    assert_eq!(
        map(set(r"{PROGRAMFILES}\Epic Games\B"), &env).status,
        blocked()
    );

    // A strange launcher does not open everything.
    let mut env = on_c();
    for root in [
        at(r"C:\", ""),
        at(r"C:\", "Program Files"),
        at(r"C:\", "Windows/x"),
    ] {
        env.launchers
            .push(sources::launcher("odd", Some(root), &[]));
    }
    for root in [r"{PROGRAMFILES}\App", r"{WINDIR}\x"] {
        assert_eq!(map(set(root), &env).status, blocked(), "{root}");
    }
}

/// A link on the real disk, in a temporary folder.
#[test]
fn links_are_followed() {
    let dir = crate::tests::temp();
    let env = Environment::fake(dir.path());
    let windows = env.known_folder(KnownFolder::WinDir).unwrap();
    let home = env.known_folder(KnownFolder::Home).unwrap();
    std::fs::create_dir_all(windows).unwrap();
    std::fs::create_dir_all(home).unwrap();
    let link = home.join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(windows, link).unwrap();
    #[cfg(windows)]
    {
        let mut mklink = std::process::Command::new("cmd");
        mklink.args(["/c", "mklink", "/J"]).arg(link).arg(windows);
        assert!(mklink.output().unwrap().status.success());
    }
    let findings = [r"{HOME}\link\new\x", r"{HOME}\other", "{HOME}"];
    let findings = findings.map(|root| finding(ID, set(root))).to_vec();
    let manifest = manifest_of(&env, findings);
    let alt = BTreeMap::new();
    let mut mapper = Mapper::new(&manifest, &env, &alt, &LocalDisk);
    let mut mapped = manifest.findings.iter().map(|f| mapper.finding(f).status);
    assert_eq!(mapped.next(), Some(blocked()));
    assert_eq!(mapped.next(), Some(PlanStatus::Ready));
    assert_eq!(mapped.next(), Some(PlanStatus::Ready));
    drop(mapped);
    let file = mapper.entry(home, &entry("link/x", None));
    assert_eq!(file, Err(BlockReason::ProtectedLocation));
    // Mapping makes nothing.
    assert!(!home.join("other").exists());
}

#[test]
fn a_missing_program_can_be_installed() {
    let mut env = on_c();
    let x86 = at(r"C:\", "Program Files (x86)");
    let disk = FakeDisk {
        links: vec![(at(r"C:\", "link"), x86.clone())],
        errors: vec![
            (at(&x86, "Ubisoft"), io::ErrorKind::NotFound),
            (at(&x86, "Here/Sub"), io::ErrorKind::NotFound),
            (at(&x86, "Closed"), io::ErrorKind::PermissionDenied),
            (at(r"C:\", "Windows/New"), io::ErrorKind::NotFound),
        ],
        ..FakeDisk::default()
    };
    let missing = unresolved(UnresolvedReason::ProgramMissing {
        app: "Game".to_owned(),
    });
    let savegames = r"{PROGRAMFILES_X86}\Ubisoft\Ubisoft Game Launcher\savegames";
    let file = json!({ "kind": "file", "path": r"{PROGRAMFILES_X86}\Ubisoft\a.ini" });
    let loose_file = json!({ "kind": "file", "path": r"{PROGRAMFILES_X86}\a.ini" });
    let run = |env: &Environment, target: Value, has_app: bool, alt: Option<PathBuf>| {
        let mut finding = finding(ID, target);
        if has_app {
            finding["app"] = game_app(json!({}));
        }
        let manifest = manifest_of(env, vec![finding]);
        let id = manifest.findings[0].id.clone();
        let alt = alt.map(|folder| (id, folder)).into_iter().collect();
        let mapped = Mapper::new(&manifest, env, &alt, &disk).finding(&manifest.findings[0]);
        let has_root = !matches!(mapped.status, PlanStatus::Unresolved { .. });
        assert_eq!(mapped.target_root.is_some(), has_root);
        mapped.status
    };
    for (target, expected) in [
        (set(savegames), missing.clone()),
        (set(r"{DRIVE:C}\link\Ubisoft"), missing.clone()),
        (file, missing),
        (loose_file, blocked()),
        (set("{PROGRAMFILES_X86}"), blocked()),
        (set(r"{PROGRAMFILES_X86}\Here\Sub"), blocked()),
        (set(r"{PROGRAMFILES_X86}\Closed\x"), blocked()),
        (set(r"{WINDIR}\New"), blocked()),
    ] {
        assert_eq!(run(&env, target.clone(), true, None), expected, "{target}");
        assert_eq!(
            run(&env, target.clone(), false, None),
            blocked(),
            "{target}"
        );
    }
    let chosen = Some(at(&x86, "Ubisoft/x"));
    assert_eq!(run(&env, set("{HOME}"), true, chosen), blocked());

    // The launcher is installed.
    let root = at(&x86, "Ubisoft/Ubisoft Game Launcher");
    env.launchers
        .push(sources::launcher("ubisoft", Some(root), &[]));
    assert_eq!(run(&env, set(savegames), true, None), PlanStatus::Ready);
}

#[test]
fn folders_that_cannot_be_verified_get_nothing() {
    let env = on_c();
    let unverified = PlanStatus::Blocked {
        reason: BlockReason::InvalidPath,
    };
    for (error, expected) in [
        (io::ErrorKind::NotFound, PlanStatus::Ready),
        (io::ErrorKind::NotADirectory, PlanStatus::Ready),
        (io::ErrorKind::PermissionDenied, PlanStatus::Ready),
        (io::ErrorKind::TimedOut, unverified.clone()),
        (io::ErrorKind::Other, unverified),
    ] {
        let disk = FakeDisk {
            errors: vec![(at(r"C:\", "Games"), error)],
            ..FakeDisk::default()
        };
        let findings = vec![
            finding(ID, set(r"{DRIVE:C}\Games\a\b")),
            finding(OTHER, set("{DRIVE:C}")),
        ];
        let manifest = manifest_of(&env, findings);
        let alt = BTreeMap::new();
        let mut mapper = Mapper::new(&manifest, &env, &alt, &disk);
        assert_eq!(mapper.finding(&manifest.findings[0]).status, expected);
        let root = mapper.finding(&manifest.findings[1]).target_root.unwrap();
        let file = mapper.entry(&root, &entry("Games/a/x", None));
        assert_eq!(file.is_ok(), expected == PlanStatus::Ready, "{error}");
    }
}
