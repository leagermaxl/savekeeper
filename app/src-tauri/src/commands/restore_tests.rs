//! Backups in a temporary folder and a fake computer. winget is never started.

use std::fs;
use std::sync::Arc;

use serde_json::{json, Value};
use sk_core::config::BackupFormat;
use sk_core::env::{Environment, KnownFolder};
use sk_core::model::{Category, Target};
use sk_restore::FoundBackup;
use tauri::async_runtime::block_on;
use tempfile::TempDir;

use super::*;
use crate::commands::backup::{start_backup, BackupOptionsDto, BackupTargetDto};
use crate::jobs::test_page::Page;
use crate::jobs::{self, JobError, JobSpec};
use crate::restore::plan_dto::RestoreWarningDto;
use crate::restore::tools::{RestoreTools, WingetState};
use crate::test_backup::TestBackup;
use crate::test_report::{report, sized};
use crate::test_state;

const GAME: &str = "3fa2c9e01b7d44aa";
const STEAM: &str = "91bd0f7e2c3a1188";
const LIST: &str = "0123456789abcdef";
const HOSTS: &str = "5c1e0a9d3b2f7e61";
const PASSWORD: &str = "correct horse battery";

struct Pc {
    dir: TempDir,
    env: Environment,
    page: Page,
}

impl Pc {
    fn new() -> Self {
        Self::with(|tools| tools)
    }

    fn with(tools: impl FnOnce(RestoreTools) -> RestoreTools) -> Self {
        let dir = tempfile::tempdir().unwrap();
        // The fake computer has a drive `C:`, and the real one has it too.
        let mut env = Environment::fake(&dir.path().join("pc"));
        env.drives.clear();
        for folder in env.known_folders.values() {
            fs::create_dir_all(folder).unwrap();
        }
        let state = AppState {
            restore_tools: tools(test_state::restore_tools(dir.path())),
            env: tokio::sync::OnceCell::new_with(Some(Arc::new(env.clone()))),
            ..test_state::state(dir.path())
        };
        Self {
            page: Page::new(state),
            dir,
            env,
        }
    }

    fn backup(&self) -> TestBackup {
        TestBackup::new(self.dir.path().join("backup"), &self.env)
    }

    /// `Game` in the documents, of whose files `old.txt` and `same.txt` are there, a finding
    /// of Steam, which is not installed, and two exports.
    fn with_backup(self) -> Self {
        let mut backup = self.backup();
        let files = [
            ("new.txt", "12345"),
            ("old.txt", "saved"),
            ("same.txt", "x"),
        ];
        backup.files(GAME, "Game: saves", r"{DOCUMENTS}\Game", &files);
        backup.files(STEAM, "Steam", r"{STEAM}\config", &[("a.vdf", "123")]);
        backup.programs(LIST, &["Valve.Steam", "Git.Git"]);
        backup.export(HOSTS, "hosts", "complete", &[("hosts", "h")]);
        self.put("old.txt", "mine!!");
        self.put("same.txt", "x");
        self.open_well(&backup.finish());
        self
    }

    fn put(&self, name: &str, content: &str) {
        let documents = self.env.known_folder(KnownFolder::Documents).unwrap();
        fs::create_dir_all(documents.join("Game")).unwrap();
        fs::write(documents.join("Game").join(name), content).unwrap();
    }

    fn open(&self, path: &str, password: Option<&str>) -> Result<JobId, CmdError> {
        let app = self.page.handle().clone();
        let password = password.map(str::to_owned);
        block_on(restore_open(
            app,
            self.page.state(),
            path.to_owned(),
            password,
        ))
    }

    fn open_well(&self, path: &str) {
        let job = self.open(path, None).unwrap();
        let events = self.page.until_end(job);
        assert_eq!(events.last().unwrap().1["outcome"], "ok", "{events:?}");
    }

    /// The error in `sk://job-finished`; nothing else has come.
    fn refused(&self, path: &str, password: Option<&str>) -> String {
        let job = self.open(path, password).unwrap();
        let events = self.page.until_end(job);
        let [(_, end)] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(
            (&end["kind"], &end["outcome"]),
            (&json!("restore_open"), &json!("error"))
        );
        assert_eq!(
            end["error"]["journal_id"],
            Value::Null,
            "the page explains it"
        );
        assert_eq!(self.state(), Value::Null);
        end["error"]["code"].as_str().unwrap().to_owned()
    }

    fn plan(&self, options: Value) -> Result<RestorePlanDto, String> {
        let options = serde_json::from_value(with_defaults(options)).unwrap();
        block_on(restore_plan(self.page.state(), options)).map_err(|error| error.code)
    }

    fn conflicts(&self, id: &str, offset: u32, limit: u32) -> Result<Vec<ConflictDto>, String> {
        let state = self.page.state();
        block_on(restore_conflicts(state, finding(id), offset, limit)).map_err(|error| error.code)
    }

    fn state(&self) -> Value {
        json!(block_on(get_restore_state(self.page.state())).unwrap())
    }

    fn close(&self) -> Result<(), String> {
        block_on(restore_close(self.page.state())).map_err(|error| error.code)
    }
}

fn finding(id: &str) -> FindingId {
    serde_json::from_value(json!(id)).unwrap()
}

fn with_defaults(options: Value) -> Value {
    let mut all = json!(RestoreOptionsDto::default());
    for (name, value) in options.as_object().unwrap() {
        assert!(all.get(name).is_some(), "{name}");
        all[name] = value.clone();
    }
    all
}

#[test]
fn found_backups() {
    let found = |path: &str, size| FoundBackup {
        path: path.into(),
        size,
        encrypted: false,
        finished_at: None,
        machine: Some("PC".to_owned()),
        status: None,
    };
    let list = vec![found("one", 7), found("two", 0)];
    let pc = Pc::with(|tools| RestoreTools {
        find_backups: Arc::new(move || list.clone()),
        ..tools
    });
    let backups = json!(block_on(find_backups(pc.page.state())).unwrap());
    assert_eq!(backups[0]["path"], "one");
    assert_eq!(backups[0]["size"], 7);
    assert_eq!(backups[1]["size"], Value::Null, "not known");
}

#[test]
fn a_backup_is_opened_and_closed() {
    let pc = Pc::new();
    assert_eq!(pc.state(), Value::Null);
    assert_eq!(pc.plan(json!({})).unwrap_err(), "restore_not_open");
    let path = pc.backup().finish();
    let job = pc.open(&path, None).unwrap();
    let events = pc.page.until_end(job);
    let [("sk://restore-opened", opened), ("sk://job-finished", end)] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!((&opened["job"], &end["job"]), (&json!(job), &json!(job)));
    assert_eq!(end["outcome"], "ok");
    assert_eq!(opened["backup"]["machine"], "FAKE-PC");
    assert_eq!(opened["backup"]["finished_at"], "2026-09-28T14:31:00Z");
    assert_eq!(opened["backup"]["status"], "complete");

    let state = pc.state();
    assert_eq!(state["backup"], opened["backup"]);
    for nothing in ["opening", "options", "installing", "installed"] {
        assert_eq!(state[nothing], Value::Null, "{nothing}");
    }
    assert_eq!(state["install_started"], false);
    assert_eq!(pc.conflicts(GAME, 0, 9).unwrap_err(), "plan_outdated");
    pc.close().unwrap();
    assert_eq!(pc.state(), Value::Null);
    assert_eq!(pc.close(), Ok(()), "nothing to close");
}

#[test]
fn errors_of_opening() {
    let pc = Pc::new();
    for path in ["", "relative", r"C:\a\..\b"] {
        assert_eq!(
            pc.open(path, None).unwrap_err().code,
            "restore_backup_missing"
        );
    }
    let gone = pc.dir.path().join("gone.zip");
    assert_eq!(
        pc.refused(gone.to_str().unwrap(), None),
        "restore_backup_missing"
    );
    let text = pc.dir.path().join("text.zip");
    fs::write(&text, "text").unwrap();
    assert_eq!(
        pc.refused(text.to_str().unwrap(), None),
        "restore_not_a_backup"
    );

    let mut backup = pc.backup();
    backup.manifest["schema_version"] = json!(99);
    assert_eq!(pc.refused(&backup.finish(), None), "restore_newer_backup");
    backup.manifest["schema_version"] = json!(1);
    backup.files(GAME, "Game", r"{DOCUMENTS}\Game", &[("a.txt", "a")]);
    let good = backup.finish();
    backup.manifest["entries"][0]["archive_path"] = json!(format!("files/{GAME}/../../evil"));
    assert_eq!(pc.refused(&backup.finish(), None), "restore_unsafe");
    fs::write(backup.path.join("manifest.json"), "{").unwrap();
    assert_eq!(pc.refused(&good, None), "restore_damaged");
}

/// SPEC-13 §4.7: the password opens the backup and is nowhere else.
#[test]
fn a_backup_with_a_password() {
    let pc = Pc::new();
    let source = pc
        .env
        .known_folder(KnownFolder::Documents)
        .unwrap()
        .join("a.txt");
    fs::write(&source, "content").unwrap();
    let mut saved = sized(r"{DOCUMENTS}\a.txt", Category::GameSave, 7);
    let Target::FileSet { root, .. } = saved.target else {
        unreachable!()
    };
    saved.target = Target::File {
        path: root,
        resolved: source,
    };
    saved.id = FindingId::for_target(&saved.target);
    let selection = [saved.id.clone()].into();
    let state = pc.page.state();
    state.open_report(report(vec![saved]), selection);
    let target = BackupTargetDto {
        parent_dir: pc.dir.path().to_str().unwrap().to_owned(),
        name: "backup".to_owned(),
    };
    let options = BackupOptionsDto {
        format: BackupFormat::Zip,
        encrypt: true,
        huge_file_confirmed: false,
    };
    let app = pc.page.handle().clone();
    let password = Some(PASSWORD.to_owned());
    let job = block_on(start_backup(app, state, target, options, password)).unwrap();
    pc.page.until_end(job);

    let path = pc.dir.path().join("backup.zip.age");
    let path = path.to_str().unwrap();
    assert_eq!(pc.refused(path, None), "restore_passphrase_required");
    assert_eq!(pc.refused(path, Some("")), "restore_passphrase_required");
    assert_eq!(
        pc.refused(path, Some("wrong horse")),
        "restore_bad_passphrase"
    );
    let job = pc.open(path, Some(PASSWORD)).unwrap();
    let events = pc.page.until_end(job);
    assert_eq!(events.last().unwrap().1["outcome"], "ok", "{events:?}");
    let journal = json!(pc
        .page
        .state()
        .journal_view()
        .to_dto(&sk_core::privacy::MessageCleaner::new(&pc.env)));
    for place in [json!(events), pc.state(), journal] {
        for secret in [PASSWORD, "wrong horse"] {
            assert!(!place.to_string().contains(secret), "{place}");
        }
    }
    assert_eq!(pc.plan(json!({})).unwrap().findings.len(), 1);
}

#[test]
fn the_plan_has_what_the_screen_shows() {
    let pc = Pc::with(|tools| RestoreTools {
        winget: |_| WingetState::Outdated,
        ..tools
    })
    .with_backup();
    let plan = json!(pc.plan(json!({})).unwrap());
    let [game, steam] = &plan["findings"].as_array().unwrap()[..] else {
        panic!("exports are no rows: {plan:#}");
    };
    assert_eq!(game["title"], "Game: saves");
    assert_eq!(game["status"], json!({ "kind": "ready" }));
    assert_eq!(
        (&game["restorable"], &game["selected"]),
        (&json!(true), &json!(true))
    );
    assert!(game["target"].as_str().unwrap().ends_with("Game"));
    let actions = &game["actions"];
    assert_eq!(actions["create"], json!({ "files": 1, "bytes": 5 }));
    assert_eq!(actions["skip"]["files"], 1);
    assert_eq!(actions["identical"]["files"], 1);
    assert_eq!(game["conflicts"], 1);

    assert_eq!(steam["status"]["kind"], "unresolved");
    assert_eq!(steam["status"]["reason"]["kind"], "program_missing");
    assert_eq!(
        (&steam["restorable"], &steam["selected"]),
        (&json!(false), &json!(false))
    );

    let programs = &plan["programs"];
    let packages: Vec<_> = programs["packages"].as_array().unwrap().iter().collect();
    assert_eq!(packages.len(), 2);
    assert_eq!(programs["winget"], "outdated");
    assert_eq!(
        (&plan["wifi"], &plan["drivers"]),
        (&Value::Null, &Value::Null)
    );
    let by_hand = json!([{ "title": "hosts", "folder": "system/hosts", "problem": null }]);
    assert_eq!(plan["by_hand"], by_hand);
    let totals = json!({ "findings": 1, "files": 1, "bytes": 5, "replaced": 0, "old_files": [] });
    assert_eq!(plan["totals"], totals);
}

#[test]
fn the_choices_of_the_user() {
    let pc = Pc::new().with_backup();
    // Not wanted: its row stays, but it does not count.
    let plan = pc.plan(json!({ "excluded": [GAME] })).unwrap();
    assert_eq!(plan.findings.len(), 2);
    assert!(plan.findings[0].restorable && !plan.findings[0].selected);
    assert_eq!(plan.findings[0].actions.create.files, 1);
    assert_eq!(plan.totals, Default::default());
    assert!(plan.programs.is_some(), "it has its own button");
    assert_eq!(pc.conflicts(GAME, 0, 9).unwrap().len(), 2);

    let strategies = json!([{ "id": GAME, "strategy": "overwrite" }]);
    let plan = pc.plan(json!({ "strategies": strategies })).unwrap();
    assert_eq!(plan.totals.replaced, 1);
    assert_eq!(plan.totals.files, 2);
    let [folder] = &plan.totals.old_files[..] else {
        panic!("{:?}", plan.totals);
    };
    assert!(folder.ends_with(".savekeeper-restore-backup"), "{folder}");

    // A finding without a place goes to the desktop or to the folder of the user.
    let to_desktop = json!([{ "id": STEAM, "name": "Steam: снимки" }]);
    let plan = pc.plan(json!({ "to_desktop": to_desktop })).unwrap();
    let target = plan.findings[1].target.clone().unwrap();
    assert!(plan.findings[1].selected);
    assert!(target.ends_with(&*format!(
        "SaveKeeper{}Steam_ снимки",
        std::path::MAIN_SEPARATOR
    )));
    let picked = pc.dir.path().join("picked");
    let folders = json!([{ "id": STEAM, "folder": picked }]);
    let plan = pc.plan(json!({ "to_desktop": to_desktop, "folders": folders }));
    let target = plan.unwrap().findings[1].target.clone().unwrap();
    assert_eq!(std::path::Path::new(&target), picked);
    let folders = json!([{ "id": STEAM, "folder": "relative" }]);
    let error = pc.plan(json!({ "folders": folders })).unwrap_err();
    assert_eq!(error, "folder_unreadable");
    // The options of the last plan are kept for a reloaded page.
    assert_eq!(pc.state()["options"]["to_desktop"], to_desktop);
}

#[test]
fn conflicts_come_in_pages() {
    let pc = Pc::new().with_backup();
    pc.plan(json!({ "strategy": "rename" })).unwrap();
    let all = json!(pc.conflicts(GAME, 0, 9).unwrap());
    assert_eq!(all[0]["kind"], "target_newer");
    assert_eq!(all[0]["action"]["kind"], "rename");
    assert!(all[0]["action"]["path"]
        .as_str()
        .unwrap()
        .contains("old (restored)"));
    assert_eq!(all[0]["saved_at"], "2026-01-10T12:00:00Z");
    assert!(all[0]["existing_at"].is_string());
    assert_eq!(
        (&all[1]["kind"], &all[2]),
        (&json!("identical"), &Value::Null)
    );
    assert_eq!(all[1]["action"]["kind"], "skip");
    assert_eq!(json!(pc.conflicts(GAME, 1, 9).unwrap())[0], all[1]);
    assert_eq!(pc.conflicts(GAME, 0, 1).unwrap().len(), 1);
    assert_eq!(pc.conflicts(GAME, 2, 9).unwrap(), []);
    assert_eq!(pc.conflicts(STEAM, 0, 9).unwrap(), []);
    assert_eq!(pc.conflicts("none", 0, 9).unwrap_err(), "unknown_finding");
}

/// The page must know them: no other folder helps a key.
#[test]
fn registry_keys_that_cannot_go_back() {
    let pc = Pc::new();
    let mut backup = pc.backup();
    backup.registry(GAME, "hklm", r"Software\Vendor");
    backup.registry(STEAM, "hkcu", r"Software\Vendor");
    backup.files(HOSTS, "Files", r"{DOCUMENTS}\Game", &[("a.txt", "a")]);
    pc.open_well(&backup.finish());
    let findings = json!(pc.plan(json!({})).unwrap().findings);
    assert_eq!(findings[0]["status"]["reason"], "foreign_hive");
    for (index, is_registry) in [(0, true), (1, true), (2, false)] {
        let finding = &findings[index];
        assert_eq!(finding["is_registry"], is_registry, "{finding:#}");
        assert_eq!(finding["registry"], Value::Null);
        assert_eq!(finding["restorable"], !is_registry);
    }
}

#[test]
fn a_backup_of_another_computer() {
    let pc = Pc::new();
    let mut backup = pc.backup();
    backup.manifest["environment"]["machine_name"] = json!("OLD-PC");
    backup.manifest["status"] = json!("verify_failed");
    pc.open_well(&backup.finish());
    let warnings = pc.plan(json!({})).unwrap().warnings;
    let machine = "OLD-PC".to_owned();
    assert!(warnings.contains(&RestoreWarningDto::DifferentMachine { machine }));
    let status = sk_backup::BackupStatus::VerifyFailed;
    assert!(warnings.contains(&RestoreWarningDto::IncompleteBackup { status }));
}

/// SPEC-13 §4.7: neither a scan nor a backup goes together with a restore.
#[test]
fn nothing_during_a_scan_or_a_backup() {
    let pc = Pc::new().with_backup();
    pc.plan(json!({})).unwrap();
    for kind in [JobKind::Scan, JobKind::Backup] {
        let spec = JobSpec {
            kind,
            progress: None,
            crashed: CmdError::new("scan_internal"),
        };
        let job = jobs::start(pc.page.handle(), spec, |job| async move {
            job.cancel.cancelled().await;
            Err(JobError::Cancelled)
        });
        let job = job.unwrap();
        assert_eq!(pc.open("C:/backup", None).unwrap_err().code, "busy");
        assert_eq!(pc.plan(json!({})).unwrap_err(), "busy");
        let app = pc.page.handle().clone();
        let ids = vec!["Git.Git".to_owned()];
        let install = block_on(restore_install_programs(app, pc.page.state(), ids));
        assert_eq!(install.unwrap_err().code, "busy");
        assert_eq!(pc.conflicts(GAME, 0, 9).unwrap().len(), 2, "still shown");
        pc.page.state().jobs.cancel(job);
        pc.page.until_end(job);
    }
    assert_ne!(pc.state(), Value::Null, "the backup is still open");
}
