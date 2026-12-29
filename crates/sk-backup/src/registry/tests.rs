//! Registry phase tests (SPEC-10 T-10-08) on `MemRegistry` and a fake
//! `reg.exe`; on every OS.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::slice::from_ref;

use sk_core::events::{BackupPhase, Event};
use sk_core::model::{Category, Score};
use sk_core::registry::{ExactValues, MemRegistry, RegData, RegValue};
use tokio::sync::mpsc::unbounded_channel;

use super::test_util::{finding, reg_text, FakeBranches, Outcome, World};
use super::*;
use crate::sink::DirSink;
use crate::FindingStatus;

const KEY: &str = r"Software\Vendor\App";

fn registry() -> MemRegistry {
    let mut registry = MemRegistry::new();
    registry.add_key(RegHive::Hkcu, KEY);
    registry
}

fn no_branches() -> FakeBranches {
    FakeBranches::new(|_| panic!("reg.exe is not needed"))
}

/// Status of the only finding and the code of its only error.
fn failure(out: &Outcome, finding: &Finding) -> (FindingStatus, ErrorCode) {
    assert_eq!(out.state.errors.len(), 1, "{:?}", out.state.errors);
    let error = &out.state.errors[0];
    assert_eq!(error.finding_id.as_ref(), Some(&finding.id));
    assert!(out.state.registry.is_empty());
    (out.state.findings[&finding.id].status(), error.code)
}

#[tokio::test]
async fn branch_goes_through_a_temporary_file() {
    let world = World::new();
    // Not ours: must survive.
    let app = finding(KEY, true);
    let foreign = world.temp().join(format!("{}.reg", app.id.as_str()));
    fs::write(&foreign, b"foreign").unwrap();
    let branches = FakeBranches::writing(b"exported");

    let mut out = world
        .run(&registry(), &branches, std::slice::from_ref(&app))
        .await;
    out.result.as_ref().unwrap();
    assert_eq!(
        *branches.calls.lock().unwrap(),
        [r"HKCU\Software\Vendor\App"]
    );
    assert_eq!(world.saved(&app), b"exported");
    assert_eq!(fs::read(&foreign).unwrap(), b"foreign");
    assert_eq!(world.temp_files(), 1);

    let file = &out.state.registry[&app.id];
    assert_eq!(
        file.archive_path,
        format!("registry/{}.reg", app.id.as_str())
    );
    assert_eq!(file.size, 8);
    assert_eq!(file.blake3, blake3::hash(b"exported").to_hex().as_str());
    assert_eq!(
        out.state.findings[&app.id].status(),
        FindingStatus::Complete
    );
    let totals = out.state.totals();
    assert_eq!((totals.files, totals.bytes, totals.errors), (1, 8, 0));
    let phase = BackupPhase::Registry;
    assert_eq!(
        out.events.try_recv().unwrap(),
        Event::BackupPhaseStarted { phase }
    );
    assert_eq!(
        out.events.try_recv().unwrap(),
        Event::BackupProgress {
            bytes_done: 8,
            bytes_total: 8,
            files_done: 1,
            files_total: 1,
            current: Some(r"HKCU\Software\Vendor\App".to_owned()),
        }
    );
}

#[tokio::test]
async fn values_of_every_type_without_subkeys() {
    let mut registry = registry();
    for (name, data) in [
        ("", RegData::String(r#"C:\a "b""#.to_owned())),
        ("binary", RegData::Binary(vec![1, 0xab])),
        ("dword", RegData::Dword(0x2a)),
        ("expand", RegData::ExpandString("%A%".to_owned())),
        (
            "multi",
            RegData::MultiString(vec!["a".to_owned(), "б".to_owned()]),
        ),
        (
            "none",
            RegData::Other {
                kind: 0,
                bytes: vec![7],
            },
        ),
        ("qword", RegData::Qword(1)),
    ] {
        registry.set_value(RegHive::Hkcu, KEY, name, data);
    }
    registry.set_string(RegHive::Hkcu, &format!(r"{KEY}\Sub"), "x", "not saved");
    let world = World::new();
    let app = finding(KEY, false);

    let out = world
        .run(&registry, &no_branches(), std::slice::from_ref(&app))
        .await;
    out.result.unwrap();
    let expected = [
        "Windows Registry Editor Version 5.00",
        "",
        r"[HKEY_CURRENT_USER\Software\Vendor\App]",
        r#"@="C:\\a \"b\"""#,
        r#""binary"=hex:01,ab"#,
        r#""dword"=dword:0000002a"#,
        r#""expand"=hex(2):25,00,41,00,25,00,00,00"#,
        r#""multi"=hex(7):61,00,00,00,31,04,00,00,00,00"#,
        r#""none"=hex(0):07"#,
        r#""qword"=hex(b):01,00,00,00,00,00,00,00"#,
        "",
        "",
    ]
    .join("\r\n");
    let bytes = world.saved(&app);
    assert_eq!(reg_text(&bytes), expected);
    let file = &out.state.registry[&app.id];
    assert_eq!(file.size, bytes.len() as u64);
    assert_eq!(file.blake3, blake3::hash(&bytes).to_hex().as_str());
    assert_eq!(world.temp_files(), 0);
}

#[tokio::test]
async fn empty_key_is_saved() {
    let world = World::new();
    let app = finding(KEY, false);
    let out = world
        .run(&registry(), &no_branches(), std::slice::from_ref(&app))
        .await;
    assert_eq!(
        out.state.findings[&app.id].status(),
        FindingStatus::Complete
    );
    assert_eq!(
        reg_text(&world.saved(&app)),
        "Windows Registry Editor Version 5.00\r\n\r\n\
         [HKEY_CURRENT_USER\\Software\\Vendor\\App]\r\n\r\n"
    );
}

#[tokio::test]
async fn missing_key_is_skipped() {
    let branches = FakeBranches::new(|_| Err(ExportError::NotAvailable));
    for recursive in [true, false] {
        let world = World::new();
        let app = finding(KEY, recursive);
        let out = world
            .run(&MemRegistry::new(), &branches, std::slice::from_ref(&app))
            .await;
        assert!(out.result.is_ok());
        assert_eq!(
            failure(&out, &app),
            (FindingStatus::Skipped, ErrorCode::NotFound)
        );
        assert_eq!(world.temp_files(), 0);
    }
}

#[tokio::test]
async fn unreadable_key_is_access_denied() {
    let mut registry = MemRegistry::new();
    registry.add_denied_key(RegHive::Hkcu, KEY);
    let branches = FakeBranches::new(|_| {
        Err(ExportError::ProcessFailed {
            code: 1,
            stderr: "ОШИБКА: Отказано в доступе.".to_owned(),
        })
    });
    for recursive in [true, false] {
        let world = World::new();
        let app = finding(KEY, recursive);
        let out = world
            .run(&registry, &branches, std::slice::from_ref(&app))
            .await;
        assert!(out.result.is_ok());
        assert_eq!(
            failure(&out, &app),
            (FindingStatus::Failed, ErrorCode::AccessDenied)
        );
    }
}

#[tokio::test]
async fn failed_reg_exe_does_not_stop_the_phase() {
    let world = World::new();
    let broken = finding(KEY, true);
    let good = finding(r"Software\Vendor", false);
    // Leaves a part of the output behind.
    let branches = FakeBranches::new(|out| {
        fs::write(out, b"part")?;
        Err(ExportError::ProcessFailed {
            code: 5,
            stderr: "boom".to_owned(),
        })
    });
    let out = world
        .run(&registry(), &branches, &[broken.clone(), good.clone()])
        .await;
    out.result.unwrap();
    assert_eq!(out.state.errors.len(), 1);
    let error = &out.state.errors[0];
    assert_eq!(error.code, ErrorCode::ExportFailed);
    assert_eq!(
        error.message,
        "external process failed with exit code 5: boom"
    );
    let status = |f: &Finding| out.state.findings[&f.id].status();
    assert_eq!(status(&broken), FindingStatus::Failed);
    assert_eq!(status(&good), FindingStatus::Complete);
    assert!(!world.out().join(registry_path(&broken.id)).exists());
    assert_eq!(world.temp_files(), 0);
}

#[tokio::test]
async fn an_incomplete_branch_is_saved_with_an_error() {
    let world = World::new();
    let app = finding(KEY, true);
    let mut branches = FakeBranches::writing(b"content");
    branches.is_whole = false;
    let out = world
        .run(&registry(), &branches, std::slice::from_ref(&app))
        .await;
    out.result.unwrap();
    assert_eq!(world.saved(&app), b"content");
    assert_eq!(out.state.findings[&app.id].status(), FindingStatus::Partial);
    let [error] = &out.state.errors[..] else {
        panic!("{:?}", out.state.errors);
    };
    assert_eq!(error.finding_id.as_ref(), Some(&app.id));
    assert_eq!(error.code, ErrorCode::Incomplete);
    assert_eq!(
        error.message,
        super::incomplete(&display(RegHive::Hkcu, KEY))
    );
}

/// The list of values breaks off after those of `readable`.
struct BrokenList {
    readable: MemRegistry,
}

impl RegistryReader for BrokenList {
    fn key_state(&self, hive: RegHive, key: &str) -> KeyState {
        self.readable.key_state(hive, key)
    }
    fn string_value(&self, hive: RegHive, key: &str, name: &str) -> Option<String> {
        self.readable.string_value(hive, key, name)
    }
    fn dword_value(&self, hive: RegHive, key: &str, name: &str) -> Option<u32> {
        self.readable.dword_value(hive, key, name)
    }
    fn subkeys(&self, hive: RegHive, key: &str) -> Vec<String> {
        self.readable.subkeys(hive, key)
    }
    fn values(&self, hive: RegHive, key: &str) -> Option<Vec<RegValue>> {
        self.readable.values(hive, key)
    }
    fn exact_values(&self, _: RegHive, _: &str) -> std::io::Result<Option<ExactValues>> {
        Err(std::io::Error::other("broken off"))
    }
}

#[tokio::test]
async fn a_broken_list_of_values_is_saved_with_an_error() {
    let mut readable = registry();
    readable.set_dword(RegHive::Hkcu, KEY, "first", 1);
    let world = World::new();
    let app = finding(KEY, false);
    let out = world
        .run(&BrokenList { readable }, &no_branches(), from_ref(&app))
        .await;
    out.result.unwrap();
    assert!(reg_text(&world.saved(&app)).contains(r#""first"=dword:00000001"#));
    assert_eq!(out.state.findings[&app.id].status(), FindingStatus::Partial);
    let codes: Vec<_> = out.state.errors.iter().map(|e| e.code).collect();
    assert_eq!(codes, [ErrorCode::Incomplete]);

    // No value at all: the key is not saved.
    let world = World::new();
    let broken = BrokenList {
        readable: registry(),
    };
    let out = world.run(&broken, &no_branches(), from_ref(&app)).await;
    out.result.as_ref().unwrap();
    assert_eq!(failure(&out, &app), (FindingStatus::Failed, ErrorCode::Io));
}

#[tokio::test]
async fn cancel_stops_the_phase_and_removes_the_temporary_file() {
    let world = World::new();
    let first = finding(KEY, true);
    let second = finding(r"Software\Vendor", false);
    let findings = [first.clone(), second.clone()];
    let cancel = world.cancel.clone();
    let branches = FakeBranches::new(move |out| {
        fs::write(out, b"part")?;
        cancel.cancel();
        Err(ExportError::Cancelled)
    });
    let out = world.run(&registry(), &branches, &findings).await;
    assert!(matches!(out.result, Err(FilesError::Cancelled)));
    assert!(out.state.findings[&first.id].interrupted);
    assert_eq!(
        out.state.findings[&first.id].status(),
        FindingStatus::Failed
    );
    assert!(!out.state.findings.contains_key(&second.id));
    assert!(out.state.errors.is_empty());
    assert_eq!(world.temp_files(), 0);
}

#[tokio::test]
async fn cancel_while_writing_leaves_no_entry() {
    let world = World::new();
    let app = finding(KEY, true);
    let cancel = world.cancel.clone();
    let branches = FakeBranches::new(move |out| {
        cancel.cancel();
        Ok(fs::write(out, b"exported")?)
    });
    let out = world
        .run(&registry(), &branches, std::slice::from_ref(&app))
        .await;
    assert!(matches!(out.result, Err(FilesError::Cancelled)));
    assert!(out.state.registry.is_empty());
    assert!(!world.out().join(registry_path(&app.id)).exists());
    assert_eq!(world.temp_files(), 0);
}

#[tokio::test]
async fn full_disk_stops_the_phase() {
    struct FullDisk;
    impl ArchiveSink for FullDisk {
        fn add_file(
            &mut self,
            _: &SinkEntry<'_>,
            _: &mut dyn Read,
            _: &CancellationToken,
        ) -> Result<u64, SinkError> {
            Err(SinkError::Target(ErrorKind::StorageFull.into()))
        }
        fn add_dir(&mut self, _: &SinkEntry<'_>) -> Result<(), SinkError> {
            Ok(())
        }
        fn size(&self) -> u64 {
            0
        }
        fn seal(&mut self) -> Result<u64, SinkError> {
            unreachable!("only the session finishes a container")
        }
        fn reopen(&mut self) -> Result<(), SinkError> {
            unreachable!("only the session finishes a container")
        }
        fn retract(&mut self, _: &str) -> Result<(), SinkError> {
            unreachable!("only the session finishes a container")
        }
        fn finish(self: Box<Self>) -> Result<u64, SinkError> {
            Ok(0)
        }
    }
    let world = World::new();
    let app = finding(KEY, false);
    let out = world
        .run_into(
            &mut FullDisk,
            &registry(),
            &no_branches(),
            std::slice::from_ref(&app),
        )
        .await;
    assert!(
        matches!(&out.result, Err(FilesError::Target(e)) if e.kind() == ErrorKind::StorageFull)
    );
    assert!(out.state.findings[&app.id].interrupted);
}

#[tokio::test]
async fn unusable_temp_folder_is_an_error_of_the_finding() {
    let world = World::new();
    let app = finding(KEY, true);
    let mut sink = DirSink::create(&world.out()).unwrap();
    let (tx, _events) = unbounded_channel();
    let mut state = FilesState::default();
    let selection = BTreeSet::from([app.id.clone()]);
    RegistryPhase {
        registry: &registry(),
        branches: &no_branches(),
        temp_dir: &world.temp().join("missing"),
        cancel: &world.cancel,
        sink: &mut sink,
        progress: &mut Progress::new(tx, 0, 0),
        state: &mut state,
    }
    .run(std::slice::from_ref(&app), &selection)
    .await
    .unwrap();
    assert_eq!(state.errors[0].code, ErrorCode::Io);
    assert_eq!(state.findings[&app.id].status(), FindingStatus::Failed);
}

#[tokio::test]
async fn only_selected_registry_findings_most_important_first() {
    let world = World::new();
    let low = finding(r"Software\Low", true);
    let mut high = finding(r"Software\High", true);
    high.score = Some(Score {
        value: 0.9,
        components: Default::default(),
    });
    let mut save = finding(r"Software\Save", true);
    save.category = Category::GameSave;
    let unselected = finding(r"Software\Unselected", true);
    let findings = [low.clone(), high.clone(), unselected, save.clone()];
    let selection = BTreeSet::from([low.id, high.id, save.id]);

    let branches = FakeBranches::writing(b"x");
    let mut sink = DirSink::create(&world.out()).unwrap();
    let (tx, _events) = unbounded_channel();
    let mut progress = Progress::new(tx, 0, 0);
    let mut state = FilesState::default();
    let registry = registry();
    let temp = world.temp();
    let mut phase = RegistryPhase {
        registry: &registry,
        branches: &branches,
        temp_dir: &temp,
        cancel: &world.cancel,
        sink: &mut sink,
        progress: &mut progress,
        state: &mut state,
    };
    // The future must be `Send`: the engine spawns the backup.
    fn send<F: std::future::Future + Send>(future: F) -> F {
        future
    }
    send(phase.run(&findings, &selection)).await.unwrap();
    assert_eq!(
        *branches.calls.lock().unwrap(),
        [
            r"HKCU\Software\Save",
            r"HKCU\Software\High",
            r"HKCU\Software\Low"
        ]
    );
}
