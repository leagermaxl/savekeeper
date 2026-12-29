use super::*;

const PASSWORD: &str = "correct horse";

/// A profile as `netsh wlan export profile key=clear` writes it.
fn profile(name: &str, protected: bool) -> String {
    format!(
        "<?xml version=\"1.0\"?>\r\n\
        <WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\">\r\n\
        \t<name>{name}</name>\r\n\t<MSM><security><sharedKey>\r\n\
        \t<keyType>passPhrase</keyType>\r\n\t<protected>{protected}</protected>\r\n\
        \t<keyMaterial>{PASSWORD}</keyMaterial>\r\n\t</sharedKey></security></MSM>\r\n\
        </WLANProfile>\r\n"
    )
}

fn pc(profiles: &[(&str, &str)]) -> Pc {
    let profiles: Vec<(String, &[u8])> = profiles
        .iter()
        .map(|(name, xml)| (format!("wifi/{name}.xml"), xml.as_bytes()))
        .collect();
    let profiles: Vec<(&str, &[u8])> = profiles.iter().map(|(p, xml)| (&**p, *xml)).collect();
    let mut pc = Pc::new();
    pc.export(WIFI, "wifi", &profiles);
    pc
}

/// Three networks: `Home`, `Cafe` and `Work`.
fn three() -> Pc {
    let [a, b, c] = ["Home", "Cafe", "Work"].map(|name| profile(name, false));
    pc(&[("1", &a), ("2", &b), ("3", &c)])
}

fn add(pc: &Pc, system: &&'static FakeSystem) -> RestoreReport {
    let plan = plan_of(pc);
    let report = run(pc, system, MockBroker::new(), &plan, only(WIFI));
    // The password is nowhere but in the file for `netsh`.
    let mut texts = vec![format!("{plan:?} {report:?}")];
    for file in fs::read_dir(data_dir(pc).join(RESTORES)).unwrap() {
        texts.push(fs::read_to_string(file.unwrap().path()).unwrap());
    }
    assert!(texts.len() >= 3);
    for text in texts {
        assert!(!text.contains(PASSWORD), "{text}");
    }
    report
}

fn results(report: &RestoreReport) -> Vec<(&str, WifiOutcome)> {
    let networks = report.wifi.iter();
    networks.map(|w| (&*w.name, w.result)).collect()
}

#[test]
fn a_network_that_fails_does_not_stop_the_others() {
    let pc = three();
    let system = leak(FakeSystem::default().ends(&[("Cafe", || Ok(1))]));
    let report = add(&pc, &system);
    let expected = [
        ("Home", WifiOutcome::Added),
        ("Cafe", WifiOutcome::Failed),
        ("Work", WifiOutcome::Added),
    ];
    assert_eq!(results(&report), expected);
    assert_eq!(report.steps.wifi, StepStatus::Done);
    assert_eq!(codes(&report), [Code::WifiAddFailed]);
    assert_eq!(report.errors[0].message, "netsh: exit code 1");
    assert_eq!(reasons(&report, WIFI), [Code::WifiAddFailed]);
    assert_eq!(system.contents()[0], profile("Home", false));
    let status: Vec<_> = records(&pc, &report).into_iter().map(|r| r.2).collect();
    let expected = [
        JournalStatus::Done,
        JournalStatus::Failed,
        JournalStatus::Done,
    ];
    assert_eq!(status, expected);
}

/// `netsh` would replace it, and its password may be a newer one.
#[test]
fn a_network_that_is_here_stays() {
    let mut system = FakeSystem::default();
    system.networks.insert("Home".to_owned());
    let system = leak(system);
    let home = profile("Home", false);
    let pc = pc(&[("1", &home), ("2", &profile("Work", false))]);
    let mut plan = plan_of(&pc);
    let report = add(&pc, &system);
    let expected = [
        ("Home", WifiOutcome::AlreadyThere),
        ("Work", WifiOutcome::Added),
    ];
    assert_eq!(results(&report), expected);
    assert_eq!(system.calls(), ["netsh Work"]);

    // Only the selected ones are tried.
    plan.wifi[1].selected = false;
    let report = run(&pc, &system, MockBroker::new(), &plan, only(WIFI));
    assert_eq!(results(&report), [("Home", WifiOutcome::AlreadyThere)]);
    plan.wifi[0].selected = false;
    let report = run(&pc, &system, MockBroker::new(), &plan, only(WIFI));
    assert_eq!(report.steps.wifi, StepStatus::Done);
    assert_eq!(system.calls().len(), 1);
}

/// Only the computer that has encrypted the password can read it.
#[test]
fn a_password_of_another_computer_is_left_out() {
    let system = leak(FakeSystem::default());
    let report = add(&pc(&[("1", &profile("Home", true))]), &system);
    assert_eq!(results(&report), [("Home", WifiOutcome::Added)]);
    let given = &system.contents()[0];
    assert!(!given.contains("keyMaterial"), "{given}");
    assert!(!given.contains("sharedKey"), "{given}");
}

#[test]
fn damaged_profiles_never_reach_netsh() {
    let pc = pc(&[
        ("changed", &profile("Home", false)),
        ("text", PASSWORD),
        ("missing", &profile("Cafe", false)),
        ("good", &profile("Work", false)),
    ]);
    let folder = pc.backup().join("system/wifi");
    fs::write(folder.join("changed.xml"), profile("Evil", false)).unwrap();
    fs::rename(folder.join("missing.xml"), folder.join("other.xml")).unwrap();
    let system = leak(FakeSystem::default());
    let report = add(&pc, &system);
    assert_eq!(system.calls(), ["netsh Work"]);
    let expected = [
        ("changed", WifiOutcome::Failed),
        ("text", WifiOutcome::Failed),
        ("missing", WifiOutcome::Failed),
        ("Work", WifiOutcome::Added),
    ];
    assert_eq!(results(&report), expected);
    let expected = [Code::Corrupted, Code::Corrupted, Code::MissingInArchive];
    assert_eq!(codes(&report), expected);
}

#[test]
fn without_wifi_the_step_is_unavailable() {
    let no_adapter = FakeSystem {
        no_adapter: true,
        ..Default::default()
    };
    let with_error = |e| FakeSystem {
        no_service: Some(e),
        ..Default::default()
    };
    for (system, status, code) in [
        (no_adapter, StepStatus::Unavailable, Code::WifiUnavailable),
        (
            with_error(|| ExportError::NotAvailable),
            StepStatus::Unavailable,
            Code::WifiUnavailable,
        ),
        // It could replace a network of the user.
        (
            with_error(|| ExportError::Timeout),
            StepStatus::Failed,
            Code::ToolTimeout,
        ),
    ] {
        let system = leak(system);
        let report = add(&three(), &system);
        assert_eq!(report.steps.wifi, status);
        assert_eq!(reasons(&report, WIFI), [code]);
        let has_error = status == StepStatus::Failed;
        assert_eq!(codes(&report), if has_error { vec![code] } else { vec![] });
        assert_eq!(report.status, RestoreStatus::Finished);
        assert_eq!(report.wifi[0].result, WifiOutcome::NotTried);
        assert!(system.calls().is_empty());
    }
}

/// It is not `netsh` that is missing.
#[test]
fn a_folder_that_cannot_be_created_is_named() {
    let pc = three();
    let system = leak(FakeSystem {
        no_work: Some(data_dir(&pc).join(RESTORES)),
        ..Default::default()
    });
    let report = add(&pc, &system);
    assert_eq!(report.steps.wifi, StepStatus::Failed);
    assert_eq!(codes(&report), [Code::Io]);
    assert!(!report.errors[0].message.is_empty());
    assert_eq!(reasons(&report, WIFI), [Code::Io]);
    assert!(system.calls().is_empty());
}

#[test]
fn a_stop_leaves_the_rest() {
    let system = leak(FakeSystem {
        cancel_at: Some("Cafe"),
        ..Default::default()
    });
    let pc = three();
    let report = add(&pc, &system);
    assert_eq!(report.status, RestoreStatus::Cancelled);
    assert_eq!(report.steps.wifi, StepStatus::Cancelled);
    let expected = [
        ("Home", WifiOutcome::Added),
        // It may be there: `netsh` was ended in the middle.
        ("Cafe", WifiOutcome::Unknown),
        ("Work", WifiOutcome::NotTried),
    ];
    assert_eq!(results(&report), expected);
    assert_eq!(reasons(&report, WIFI), [Code::Cancelled]);
    assert_eq!(system.calls().len(), 2);
    let last = records(&pc, &report).pop().unwrap();
    assert_eq!(last.2, JournalStatus::Pending);
}

#[test]
fn a_network_whose_netsh_does_not_end_is_unknown() {
    let system = leak(FakeSystem::default().ends(&[("Cafe", || Err(ExportError::Timeout))]));
    let report = add(&three(), &system);
    let expected = [
        ("Home", WifiOutcome::Added),
        ("Cafe", WifiOutcome::Unknown),
        ("Work", WifiOutcome::Added),
    ];
    assert_eq!(results(&report), expected);
    assert_eq!(codes(&report), [Code::ToolTimeout]);
}

/// The disk of the journal is full right after `netsh`.
#[test]
fn an_added_network_is_reported_without_a_journal() {
    let system = leak(FakeSystem::default());
    let report = run_with_lines(&three(), &system, 1, only(WIFI));
    assert_eq!(report.status, RestoreStatus::Interrupted);
    let expected = [
        ("Home", WifiOutcome::Added),
        ("Cafe", WifiOutcome::NotTried),
        ("Work", WifiOutcome::NotTried),
    ];
    assert_eq!(results(&report), expected);
}
