//! Real backups of a fake computer in a temporary folder.

use std::fs;
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use sk_core::config::BackupFormat;
use sk_core::env::Environment;
use sk_core::model::{Category, Finding, ScanReport, Target};
use tauri::async_runtime::block_on;
use tempfile::TempDir;

use super::*;
use crate::backup_result::tests::manifest;
use crate::commands::backup::{
    finalize_backup, get_backup_result, get_locked, retry_locked, start_backup, BackupOptionsDto,
    BackupTargetDto,
};
use crate::commands::system::{open_path, OpenTarget};
use crate::error::CmdError;
use crate::explorer::Place;
use crate::jobs::test_page::{Page, Received};
use crate::state::AppState;
use crate::test_report::{report, sized};
use crate::test_state;

const PASSWORD: &str = "correct horse battery";

const OPTIONS: BackupOptionsDto = BackupOptionsDto {
    format: BackupFormat::Dir,
    encrypt: false,
    huge_file_confirmed: false,
};

/// A page with a report about two files, `a.txt` and `b.txt`; both are selected.
struct Pc {
    dir: TempDir,
    page: Page,
    /// What the Explorer was asked for.
    shown: std::sync::Arc<std::sync::Mutex<Vec<Place>>>,
}

impl Pc {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        // The fake computer has a drive `C:`, and the real one has it too.
        let mut env = Environment::fake(&dir.path().join("pc"));
        env.drives.clear();
        fs::create_dir(dir.path().join("target")).unwrap();
        let shown = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let explorer = std::sync::Arc::clone(&shown);
        let state = AppState {
            env: tokio::sync::OnceCell::new_with(Some(std::sync::Arc::new(env))),
            explorer: std::sync::Arc::new(move |_, place| {
                explorer.lock().unwrap().push(place.clone());
                Ok(())
            }),
            ..test_state::state(dir.path())
        };
        let source = dir.path().join("pc").join("source");
        fs::create_dir_all(&source).unwrap();
        let findings: Vec<Finding> = ["a.txt", "b.txt"]
            .map(|name| {
                fs::write(source.join(name), "content").unwrap();
                let mut finding = sized(&format!(r"{{HOME}}\{name}"), Category::GameSave, 7);
                let Target::FileSet { root, .. } = finding.target else {
                    unreachable!()
                };
                finding.target = Target::File {
                    path: root,
                    resolved: source.join(name),
                };
                finding.id = sk_core::model::FindingId::for_target(&finding.target);
                finding
            })
            .into();
        let selection = findings.iter().map(|finding| finding.id.clone()).collect();
        state.open_report(report(findings), selection);
        Self {
            page: Page::new(state),
            dir,
            shown,
        }
    }

    fn target(&self) -> std::path::PathBuf {
        self.dir.path().join("target")
    }

    #[cfg(windows)]
    fn source(&self, name: &str) -> std::path::PathBuf {
        self.dir.path().join("pc").join("source").join(name)
    }

    fn start(&self, options: BackupOptionsDto, password: Option<&str>) -> Result<JobId, CmdError> {
        let target = BackupTargetDto {
            parent_dir: self.target().to_str().unwrap().to_owned(),
            name: "backup".to_owned(),
        };
        let app = self.page.handle().clone();
        let password = password.map(str::to_owned);
        block_on(start_backup(
            app,
            self.page.state(),
            target,
            options,
            password,
        ))
    }

    fn result(&self, job: JobId) -> Option<Value> {
        let result = block_on(get_backup_result(self.page.state(), job)).unwrap();
        result.map(|result| json!(result))
    }

    fn open(&self, target: OpenTarget) -> Result<(), String> {
        block_on(open_path(self.page.state(), target)).map_err(|error| error.code)
    }

    /// Names in the folder of the backup.
    fn written(&self) -> Vec<String> {
        let names = fs::read_dir(self.target()).unwrap();
        names
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// Kinds of the records in the Journal.
    fn journal(&self) -> Value {
        json!(block_on(crate::commands::journal::get_journal(self.page.state())).unwrap())
    }
}

/// The outcome in `sk://job-finished`, and the result that has come before it. The result goes to
/// the page directly, events of the engine through the queue of the bridge, so on a busy computer
/// some of them come between the two.
fn finished(events: &[Received]) -> (&Value, &Value) {
    let Some((("sk://job-finished", end), before)) = events.split_last() else {
        panic!("{events:?}");
    };
    let last = before.iter().rfind(|(name, _)| *name != "sk://event");
    let Some(("sk://backup-finished", result)) = last else {
        panic!("{events:?}");
    };
    assert_eq!(end["kind"], "backup");
    assert_eq!(result["job"], end["job"]);
    (&end["outcome"], &result["result"])
}

fn phases(events: &[Received]) -> Vec<&str> {
    let phases = events.iter().filter_map(|(_, payload)| {
        let event = payload.get("event")?;
        (event["type"] == "backup_phase_started").then(|| event["phase"].as_str().unwrap())
    });
    phases.collect()
}

#[test]
fn a_late_engine_event_may_come_after_the_result() {
    let events = [
        ("sk://backup-finished", json!({ "job": 1, "result": "r" })),
        ("sk://event", json!({ "job": 1 })),
        (
            "sk://job-finished",
            json!({ "job": 1, "kind": "backup", "outcome": "ok" }),
        ),
    ];
    assert_eq!(finished(&events), (&json!("ok"), &json!("r")));
}

#[test]
fn a_backup_from_the_start_to_the_report() {
    let pc = Pc::new();
    let job = pc.start(OPTIONS, None).unwrap();
    let events = pc.page.until_end(job);
    let (outcome, result) = finished(&events);
    assert_eq!(outcome, "ok");
    assert_eq!(result["outcome"], "complete");
    assert_eq!(result["findings"], 2);
    assert_eq!(result["bytes"], 14);
    assert_eq!(result["verified"], true);
    assert_eq!(pc.result(job).as_ref(), Some(result));
    let phases = phases(&events);
    assert!(phases.contains(&"files"), "{events:?}");
    assert_eq!(phases.last(), Some(&"finish"));
    assert_eq!(pc.written(), ["backup"]);

    let output = pc.target().join("backup");
    assert_eq!(pc.open(OpenTarget::BackupOutput { job }), Ok(()));
    assert_eq!(pc.open(OpenTarget::Report { job }), Ok(()));
    let shown = [
        Place::File(output.clone()),
        Place::Document(output.join("report.html")),
    ];
    assert_eq!(*pc.shown.lock().unwrap(), shown);
    // Another backup, and a path that is not one of the result.
    let missing = Err("file_missing".to_owned());
    let nobody = JobId::nil();
    assert_eq!(
        pc.open(OpenTarget::BackupOutput { job: nobody }),
        missing.clone()
    );
    assert_eq!(pc.open(OpenTarget::Report { job: nobody }), missing.clone());
    let path = output.to_str().unwrap().to_owned();
    assert_eq!(
        pc.open(OpenTarget::BackupLeftover { job, path }),
        missing.clone()
    );
    assert_eq!(pc.shown.lock().unwrap().len(), 2);
}

/// The password opens the backup and is nowhere else.
#[test]
fn the_password_is_only_in_the_backup() {
    let pc = Pc::new();
    let options = BackupOptionsDto {
        format: BackupFormat::Zip,
        encrypt: true,
        ..OPTIONS
    };
    for short in [None, Some(""), Some("1234567")] {
        let error = pc.start(options.clone(), short).unwrap_err();
        assert_eq!(error.code, "passphrase_required");
    }
    let job = pc.start(options, Some(PASSWORD)).unwrap();
    let events = pc.page.until_end(job);
    let (outcome, result) = finished(&events);
    assert_eq!(outcome, "ok", "{events:?}");
    assert_eq!(result["encrypted"], true);
    assert_eq!(result["has_report"], false);
    assert_eq!(pc.written(), ["backup.README.txt", "backup.zip.age"]);
    assert_eq!(
        phases(&events)[phases(&events).len() - 3..],
        ["encrypt", "check_encrypted", "finish"]
    );
    let told = format!("{events:?}{}", pc.journal());
    assert!(!told.contains(PASSWORD));
}

/// Without encryption the password is not even looked at.
#[test]
fn a_backup_without_encryption_ignores_the_password() {
    let pc = Pc::new();
    let job = pc.start(OPTIONS, Some("1")).unwrap();
    let events = pc.page.until_end(job);
    assert_eq!(finished(&events).1["encrypted"], false);
}

/// The drive was unplugged since the page has looked.
#[test]
fn a_place_that_cannot_be_used_is_refused() {
    let pc = Pc::new();
    fs::remove_dir(pc.target()).unwrap();
    let error = pc.start(OPTIONS, None).unwrap_err();
    assert_eq!(error, CmdError::new("backup_blocked"));
    // A refusal is not a problem of the program.
    assert_eq!(pc.journal()["records"], json!([]), "{}", pc.journal());
    assert!(pc.page.is_silent(Duration::from_millis(50)));
}

#[test]
fn a_huge_file_needs_a_confirmation() {
    let pc = Pc::new();
    let state = pc.page.state();
    let (mut report, selection) = state
        .with_selection(|report, selection| (ScanReport::clone(report), selection.clone()))
        .unwrap();
    let stats = report.findings[0].stats.as_mut().unwrap();
    stats.largest_file_bytes = Some(60 << 30);
    state.open_report(report, selection);
    let error = pc.start(OPTIONS, None).unwrap_err();
    assert_eq!(error, CmdError::new("huge_file_not_confirmed"));
    let options = BackupOptionsDto {
        huge_file_confirmed: true,
        ..OPTIONS
    };
    let job = pc.start(options, None).unwrap();
    pc.page.until_end(job);
}

/// The next backup replaces the result, and nobody can answer one that does not ask.
#[test]
fn only_the_last_result_is_kept() {
    let pc = Pc::new();
    let first = pc.start(OPTIONS, None).unwrap();
    pc.page.until_end(first);
    let error = block_on(retry_locked(pc.page.state(), first)).unwrap_err();
    assert_eq!(error, CmdError::new("not_waiting"));
    let error = block_on(finalize_backup(pc.page.state(), first)).unwrap_err();
    assert_eq!(error, CmdError::new("not_waiting"));
    assert_eq!(block_on(get_locked(pc.page.state(), first)), Ok(None));

    let options = BackupOptionsDto {
        format: BackupFormat::Zip,
        ..OPTIONS
    };
    let second = pc.start(options, None).unwrap();
    assert_eq!(pc.result(first), None);
    pc.page.until_end(second);
    assert!(pc.result(second).is_some());
}

/// A source that is gone is told in the result and in the Journal.
#[test]
fn a_backup_with_issues_gets_into_the_journal() {
    let pc = Pc::new();
    fs::remove_file(pc.dir.path().join("pc").join("source").join("a.txt")).unwrap();
    let job = pc.start(OPTIONS, None).unwrap();
    let events = pc.page.until_end(job);
    let (outcome, result) = finished(&events);
    assert_eq!(outcome, "ok");
    assert_eq!(result["outcome"], "with_issues");
    assert_eq!(result["not_saved_total"], 1);
    assert_eq!(result["not_saved"][0]["code"], "not_found");
    let journal = pc.journal();
    let record = &journal["records"][0];
    assert_eq!(record["action"]["job"], json!(job), "{journal}");
    assert_eq!(journal["records"].as_array().unwrap().len(), 1);
}

#[test]
fn a_crash_has_a_result_too() {
    let pc = Pc::new();
    let spec = JobSpec {
        kind: JobKind::Backup,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let job = super::super::start(pc.page.handle(), spec, |_| async { panic!("made up") }).unwrap();
    pc.page.until_end(job);
    let result = pc.result(job).unwrap();
    assert_eq!(result["outcome"], "failed");
    assert_eq!(result["error"]["code"], "scan_internal");
}

/// Runs `write` instead of a real backup.
fn ending(pc: &Pc, write: impl Future<Output = BackupEnded> + Send + 'static) -> Vec<Received> {
    let spec = JobSpec {
        kind: JobKind::Backup,
        progress: None,
        crashed: CmdError::new("scan_internal"),
    };
    let app = pc.page.handle().clone();
    let work = move |job: JobContext| async move {
        end(&app, job.id, &job.cancel.child_token(), write).await
    };
    let job = super::super::start(pc.page.handle(), spec, work).unwrap();
    pc.page.until_end(job)
}

/// The page and the Journal learn of it like of any other failure, and nothing writes on.
#[test]
fn a_crash_around_the_writer_is_a_failed_backup() {
    let pc = Pc::new();
    let events = ending(&pc, async { panic!("made up") });
    let (outcome, result) = finished(&events);
    assert_eq!(
        (outcome.as_str(), &result["outcome"]),
        (Some("error"), &json!("failed"))
    );
    let journal = pc.journal();
    let record = &journal["records"][0];
    assert_eq!(record["kind"], "backup_failed", "{journal}");
    assert_eq!(record["id"], result["error"]["journal_id"]);
}

#[test]
fn losses_of_a_backup_that_was_not_renamed_get_into_the_journal() {
    let pc = Pc::new();
    let id = "0000000000000001";
    let finding = json!({ "id": id, "title": "Game", "category": "game_save", "status": "partial",
        "target": { "kind": "file", "path": "{HOME}\\a" }, "sensitivity": "none" });
    let locked = json!([{ "finding_id": id, "source": "{HOME}\\a", "processes": [] }]);
    let error = BackupError::Rename {
        partial: pc.target().join("backup.partial"),
        unencrypted_copy: None,
        manifest: Box::new(manifest(json!([finding]), locked, json!([]))),
        source: std::io::Error::other("held"),
    };
    let target = pc.target();
    let events = ending(&pc, async move { BackupEnded::stopped(error, &target) });
    let (outcome, result) = finished(&events);
    assert_eq!(
        (outcome.as_str(), &result["outcome"]),
        (Some("error"), &json!("not_renamed"))
    );
    assert_eq!(result["not_saved_total"], 1);
    let journal = pc.journal();
    assert_eq!(
        journal["records"][0]["kind"], "backup_not_saved",
        "{journal}"
    );
}

/// Files that another program holds open.
#[cfg(windows)]
mod locked {
    use std::fs::{File, OpenOptions};
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;

    fn lock(path: &Path) -> File {
        let mut options = OpenOptions::new();
        options.read(true).share_mode(0).open(path).unwrap()
    }

    /// Up to the question about the locked files.
    fn asked(pc: &Pc) -> Value {
        let mut events = pc.page.until(|(name, _)| *name == "sk://backup-locked");
        events.pop().unwrap().1
    }

    fn files(event: &Value) -> usize {
        let apps = event["apps"].as_array().unwrap();
        apps.iter()
            .map(|app| app["files"].as_array().unwrap().len())
            .sum()
    }

    #[test]
    fn a_retry_saves_what_is_free_and_asks_again() {
        let pc = Pc::new();
        let a = lock(&pc.source("a.txt"));
        let b = lock(&pc.source("b.txt"));
        let job = pc.start(OPTIONS, None).unwrap();
        let event = asked(&pc);
        assert_eq!(event["job"], json!(job));
        assert_eq!(event["retried"], Value::Null);
        assert_eq!(files(&event), 2, "{event}");
        let state = block_on(get_locked(pc.page.state(), job)).unwrap();
        assert_eq!(json!(state), event["apps"]);
        assert_eq!(pc.result(job), None);

        drop(a);
        block_on(retry_locked(pc.page.state(), job)).unwrap();
        let event = asked(&pc);
        assert_eq!(event["retried"], json!({ "saved": 1, "failed": 0 }));
        assert_eq!(files(&event), 1);

        drop(b);
        block_on(retry_locked(pc.page.state(), job)).unwrap();
        let events = pc.page.until_end(job);
        let (outcome, result) = finished(&events);
        assert_eq!(
            (outcome.as_str(), &result["outcome"]),
            (Some("ok"), &json!("complete"))
        );
    }

    #[test]
    fn a_backup_ends_without_them() {
        let pc = Pc::new();
        let _held = lock(&pc.source("a.txt"));
        let job = pc.start(OPTIONS, None).unwrap();
        asked(&pc);
        // Nobody but the user ends the waiting. Events of the engine from before the question
        // may still come: they take another way to the page.
        let events = pc.page.during(Duration::from_millis(300));
        assert!(
            events.iter().all(|(name, _)| *name == "sk://event"),
            "{events:?}"
        );
        assert_eq!(pc.result(job), None);
        block_on(finalize_backup(pc.page.state(), job)).unwrap();
        // Only the first answer counts.
        let error = block_on(retry_locked(pc.page.state(), job)).unwrap_err();
        assert_eq!(error.code, "not_waiting");
        let events = pc.page.until_end(job);
        let (_, result) = finished(&events);
        assert_eq!(result["outcome"], "with_issues");
        assert_eq!(result["not_saved"][0]["code"], "locked");
        assert_eq!(result["not_saved"][0]["files"], 1);
    }

    /// The question does not keep the backup alive, and nothing stays in the target.
    #[test]
    fn cancel_works_while_it_waits() {
        let pc = Pc::new();
        let _held = lock(&pc.source("a.txt"));
        let job = pc.start(OPTIONS, None).unwrap();
        asked(&pc);
        pc.page.state().jobs.cancel(job);
        assert_eq!(block_on(get_locked(pc.page.state(), job)), Ok(None));
        let error = block_on(finalize_backup(pc.page.state(), job)).unwrap_err();
        assert_eq!(error.code, "not_waiting");
        let events = pc.page.until_end(job);
        let (outcome, result) = finished(&events);
        assert_eq!(outcome, "cancelled");
        assert_eq!(result["outcome"], "cancelled");
        assert_eq!(result["path"], Value::Null);
        assert_eq!(pc.written(), [""; 0]);
        assert_eq!(pc.journal()["records"], json!([]));
    }
}
