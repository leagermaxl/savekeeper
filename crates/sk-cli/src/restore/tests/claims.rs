//! `restore` says only what is certain: about files that are for the user, and about what can be
//! undone.

use sk_restore::{JournalRecord, RestoreErrorCode};

use super::*;
use crate::restore::result_text::undo;

/// Lines of the section with this heading.
fn section(lines: &[String], heading: &str) -> Vec<String> {
    let mut lines = lines.iter().skip_while(|line| !line.contains(heading));
    lines.next();
    let names = lines.take_while(|line| line.starts_with("    "));
    names.map(|line| line.trim().to_owned()).collect()
}

/// Name and content of every file of an export.
type Files = &'static [(&'static str, &'static str)];

const WHOLE: &str = "their files in the backup are for you";
const PART: &str = "NOT ALL of these is in the backup";
const NONE: &str = "these are NOT in the backup";

/// The user may delete the original of what is said to be in the backup.
#[tokio::test]
async fn only_saved_exports_are_said_to_be_in_the_backup() {
    let mut pc = Pc::with_game();
    let files: Files = &[("x", "x")];
    let exports: [(&str, &str, &str, Files); 8] = [
        ("0000000000000001", "hosts", "complete", files),
        ("0000000000000002", "git-bundle", "failed", &[]),
        ("0000000000000003", "env-vars", "unavailable", &[]),
        ("0000000000000004", "fonts", "elevation_denied", &[]),
        ("0000000000000005", "printers", "failed", files),
        ("0000000000000006", "registry-user", "complete", files),
        ("0000000000000007", "checklist", "complete", &[]),
        ("0000000000000008", "windows-info", "complete", files),
    ];
    for (id, exporter, status, files) in exports {
        pc.saved.export(id, exporter, status, files);
    }
    let manifest = &mut pc.saved.manifest;
    manifest["findings"][6]["status"] = "partial".into();
    // The backup was stopped before the last one.
    let records = manifest["exports"].as_array_mut().unwrap();
    records.pop();

    for is_dry in [true, false] {
        // The exit code is about the steps.
        assert_eq!(pc.run(FILES, is_dry).await.unwrap(), Status::Success);
        let lines = if is_dry { &pc.out } else { &pc.err };
        let lines = lines.borrow();
        assert_eq!(section(&lines, WHOLE), ["hosts (system/hosts)"]);
        assert_eq!(
            section(&lines, PART),
            [
                "printers (system/printers): the export failed",
                "registry-user (system/registry-user): some of its files could not be saved",
            ]
        );
        assert_eq!(
            section(&lines, NONE),
            [
                "git-bundle (git-bundle): the export failed",
                "env-vars (env-vars): there was nothing to export, or the other computer could \
                 not do it",
                "fonts (fonts): administrator rights were not allowed when the backup was made",
                "checklist (checklist): the export has no files",
                "windows-info (windows-info): the backup ended before it was saved",
            ]
        );
    }
}

/// `--verify` reads them too.
#[tokio::test]
async fn damaged_files_for_the_user_are_found() {
    let mut pc = Pc::with_game();
    let files = [("hosts", "x")];
    pc.saved.export(TWO, "hosts", "complete", &files);
    fs::write(pc.saved.path.join("system/hosts/hosts"), "y").unwrap();
    pc.verify = true;
    assert_eq!(pc.run(FILES, true).await.unwrap(), Status::Warnings);
    let lines = pc.out.borrow();
    assert!(section(&lines, WHOLE).is_empty());
    let expected = ["hosts (system/hosts): files are damaged or missing"];
    assert_eq!(section(&lines, PART), expected);
}

/// A step that is not named, but would have nothing.
#[tokio::test]
async fn a_step_without_content_is_not_offered() {
    let mut pc = Pc::with_game();
    pc.saved.export(TWO, "wifi", "unavailable", &[]);
    pc.saved
        .export(THREE, "drivers", "complete", &[("a.inf", "a")]);
    pc.run(FILES, true).await.unwrap();
    let text = pc.out.borrow().join("\n");
    assert!(
        text.contains("--steps does not name it: drivers\n"),
        "{text}"
    );
    assert!(
        text.contains("The backup has nothing for: wifi\n"),
        "{text}"
    );
}

#[tokio::test]
async fn an_elevated_process_expects_no_question() {
    let mut pc = Pc::with_drivers(Arc::new(MockBroker::new()));
    let asks = "Windows will ask for administrator rights";
    pc.run(DRIVERS, true).await.unwrap();
    assert!(pc.out.borrow().join("\n").contains(asks));
    pc.env.is_elevated = true;
    pc.run(DRIVERS, true).await.unwrap();
    assert!(!pc.out.borrow().join("\n").contains(asks));
}

fn record(action: &str, status: &str) -> JournalRecord {
    let json = serde_json::json!({ "action": action, "status": status, "target": "x" });
    serde_json::from_value(json).unwrap()
}

const NOTHING: &str = "Undo: nothing was changed";

/// Every action in every state.
#[test]
fn nothing_was_changed_is_said_only_if_that_is_certain() {
    assert_eq!(undo(Some(&[])), NOTHING);
    for (action, is_undoable) in [
        ("create_dir", true),
        ("create", true),
        ("overwrite", true),
        ("rename", true),
        ("import_registry", true),
        ("install_program", false),
        ("add_wifi", false),
        ("install_drivers", false),
    ] {
        for status in ["pending", "done"] {
            let text = undo(Some(&[record(action, status)]));
            assert_ne!(text, NOTHING, "{action} {status}");
            assert_eq!(text.contains("Undo: possible"), is_undoable, "{action}");
        }
        assert_eq!(undo(Some(&[record(action, "failed")])), NOTHING, "{action}");
    }
    for (action, status) in [("skip", "done"), ("identical", "done"), ("fail", "failed")] {
        assert_eq!(undo(Some(&[record(action, status)])), NOTHING);
    }
    let both = [record("create", "done"), record("install_program", "done")];
    assert!(undo(Some(&both)).contains("drivers stay"));
    assert!(undo(None).contains("not known"));
}

/// The old file is moved away: the journal is the way back to it.
#[test]
fn an_old_file_that_was_moved_away_can_be_undone() {
    let mut moved = record("overwrite", "pending");
    moved.code = Some(RestoreErrorCode::OldFileMoved);
    assert!(undo(Some(&[moved])).contains("Undo: possible"));
}

/// Nothing is written of a damaged key, though it is counted as failed. The key does not exist:
/// `reg.exe` is not started.
#[tokio::test]
async fn a_damaged_key_leaves_nothing_to_undo() {
    let mut pc = Pc::new();
    let key = r"Software\SaveKeeperTest\no-such-key";
    let target = serde_json::json!({
        "kind": "registry", "hive": "hkcu", "key": key, "recursive": true
    });
    pc.saved.finding(ONE, "Key", target);
    let path = format!("registry/{ONE}.reg");
    fs::create_dir(pc.saved.path.join("registry")).unwrap();
    fs::write(pc.saved.path.join(&path), "damaged").unwrap();
    let finding = &mut pc.saved.manifest["findings"][0];
    finding["archive_path"] = path.into();
    finding["size"] = 7.into();
    finding["blake3"] = "00".repeat(32).into();
    let steps = ApplySteps {
        files: false,
        registry: true,
        ..FILES
    };
    assert_eq!(pc.run(steps, false).await.unwrap(), Status::Warnings);
    assert_eq!(pc.report()["registry"]["failed"], 1);
    assert!(pc.told().ends_with(NOTHING), "{}", pc.told());
}

/// After a timeout Windows may have got a part of the drivers.
#[tokio::test]
async fn drivers_after_a_timeout_may_be_installed() {
    let late = MockBroker::new().with_result(Err(ElevationError::Timeout));
    let pc = Pc::with_drivers(Arc::new(late));
    assert_eq!(pc.run(DRIVERS, false).await.unwrap(), Status::Warnings);
    let told = pc.told();
    assert!(told.contains("which Windows may have got or not"), "{told}");
    assert!(told.contains("Undo: not possible"), "{told}");
}

#[test]
fn hidden_characters_are_shown() {
    let hidden = "\u{ad}\u{180e}\u{200b}\u{2066}\u{feff}\u{fff9}\u{fffb}\u{e0001}\u{e007f}";
    assert_eq!(clean(hidden), "\u{fffd}".repeat(hidden.chars().count()));
}
