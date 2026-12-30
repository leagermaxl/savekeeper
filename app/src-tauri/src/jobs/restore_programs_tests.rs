//! Installations with a winget that is made up here.

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde_json::{json, Value};
use sk_core::env::{Environment, KnownFolder, LauncherInfo};
use sk_core::events::InstallStage;
use sk_restore::RestoreReport;
use tauri::async_runtime::block_on;
use tempfile::TempDir;

use super::*;
use crate::commands::restore::{restore_close, restore_install_programs, restore_plan};
use crate::jobs::test_page::{Page, Received};
use crate::restore::options::RestoreOptionsDto;
use crate::restore::plan_dto::RestorePlanDto;
use crate::restore::programs::tests::restore_report;
use crate::restore::tools::{Install, RestoreTools, WingetState};
use crate::test_backup::TestBackup;
use crate::test_state;

const APP: &str = "91bd0f7e2c3a1188";
const LIST: &str = "0123456789abcdef";

struct Pc {
    _dir: TempDir,
    page: Page,
}

impl Pc {
    /// An open backup with two packages and the settings of Steam, which is installed as soon as
    /// `is_installed` says so.
    fn new(is_installed: Arc<AtomicBool>, install: Arc<Install>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut env = Environment::fake(&dir.path().join("pc"));
        env.drives.clear();
        for folder in env.known_folders.values() {
            fs::create_dir_all(folder).unwrap();
        }
        let mut backup = TestBackup::new(dir.path().join("backup"), &env);
        backup.programs(LIST, &["Valve.Steam", "Git.Git"]);
        backup.files(APP, "Steam", r"{STEAM}\config", &[("a.vdf", "123")]);
        let path = backup.finish();

        let steam = env
            .known_folder(KnownFolder::Documents)
            .unwrap()
            .join("Steam");
        let detect = move || {
            let mut env = env.clone();
            if is_installed.load(Ordering::SeqCst) {
                fs::create_dir_all(&steam).unwrap();
                env.launchers = vec![LauncherInfo {
                    id: "steam".to_owned(),
                    root: Some(steam.clone()),
                    user_ids: Vec::new(),
                    games: Vec::new(),
                }];
            }
            Ok(env)
        };
        let tools = RestoreTools {
            detect: Arc::new(detect),
            winget: |_| WingetState::Ready,
            install,
            ..test_state::restore_tools(dir.path())
        };
        let state = AppState {
            restore_tools: tools,
            ..test_state::state(dir.path())
        };
        let page = Page::new(state);
        let job = crate::jobs::restore_open::start(page.handle(), path.into(), None).unwrap();
        page.until_end(job);
        Self { _dir: dir, page }
    }

    fn plan(&self) -> Result<RestorePlanDto, String> {
        let options = RestoreOptionsDto::default();
        block_on(restore_plan(self.page.state(), options)).map_err(|error| error.code)
    }

    fn install(&self, ids: &[&str]) -> Result<JobId, String> {
        let ids = ids.iter().map(|id| (*id).to_owned()).collect();
        let app = self.page.handle().clone();
        let started = restore_install_programs(app, self.page.state(), ids);
        block_on(started).map_err(|error| error.code)
    }

    fn state(&self) -> Value {
        json!(self.page.state().restore.state())
    }
}

type Report = Result<RestoreReport, RestoreError>;

/// Sends the stages of every selected program and ends with `report`.
fn quick(report: impl Fn(&[&str]) -> Report + Send + Sync + 'static) -> Arc<Install> {
    Arc::new(move |_, prepared, events, _| {
        let programs = prepared.plan.programs.as_ref().unwrap();
        let selected = programs.packages.iter().filter(|program| program.selected);
        let ids: Vec<&str> = selected.map(|program| program.package.as_str()).collect();
        for id in &ids {
            for stage in [InstallStage::Started, InstallStage::Installed] {
                let id = (*id).to_owned();
                events.send(Event::ProgramInstall { id, stage }).unwrap();
            }
        }
        let report = report(&ids);
        Box::pin(async move { report })
    })
}

fn all_installed(ids: &[&str]) -> Report {
    let programs: Vec<_> = ids.iter().map(|id| (*id, "installed")).collect();
    Ok(restore_report("finished", "done", &programs))
}

/// The result, which has come before `sk://job-finished`, and the end.
fn result_of(events: &[Received]) -> (&Value, &Value) {
    let result = events
        .iter()
        .position(|(name, _)| *name == "sk://restore-programs-finished");
    let (end, before) = events.split_last().unwrap();
    assert_eq!(end.1["kind"], "restore_programs");
    (&before[result.unwrap()].1["result"], &end.1)
}

/// FR-13-18: the plan after an installation sees the new programs.
#[test]
fn a_new_program_gives_a_place() {
    let is_installed = Arc::new(AtomicBool::new(false));
    let done = Arc::clone(&is_installed);
    let pc = Pc::new(
        is_installed,
        quick(move |ids| {
            done.store(true, Ordering::SeqCst);
            all_installed(ids)
        }),
    );
    assert_eq!(
        pc.install(&["Git.Git"]).unwrap_err(),
        "plan_outdated",
        "none"
    );
    let plan = pc.plan().unwrap();
    assert!(!plan.findings[0].restorable);
    assert_eq!(pc.state()["install_started"], false, "only refusals so far");
    assert_eq!(plan.programs.unwrap().winget, Some(WingetState::Ready));
    for ids in [&[][..], &["Not.There"], &["Git.Git", "Not.There"]] {
        assert_eq!(pc.install(ids).unwrap_err(), "unknown_program");
    }

    let job = pc.install(&["Git.Git", "Valve.Steam"]).unwrap();
    let events = pc.page.until_end(job);
    let stages: Vec<_> = events
        .iter()
        .filter(|(name, _)| *name == "sk://event")
        .map(|(_, payload)| {
            assert_eq!(payload["kind"], "restore_programs");
            let event = &payload["event"];
            assert_eq!(event["type"], "program_install");
            (
                event["id"].as_str().unwrap(),
                event["stage"].as_str().unwrap(),
            )
        })
        .collect();
    let expected = [
        ("Valve.Steam", "started"),
        ("Valve.Steam", "installed"),
        ("Git.Git", "started"),
        ("Git.Git", "installed"),
    ];
    assert_eq!(stages, expected, "in the order of the plan");
    let (result, end) = result_of(&events);
    assert_eq!(
        (&result["outcome"], &result["installed"]),
        (&json!("finished"), &json!(2))
    );
    assert_eq!(end["outcome"], "ok");
    assert_eq!(&pc.state()["installed"], result);
    assert_eq!(pc.state()["installing"], Value::Null);

    assert_eq!(pc.install(&["Git.Git"]).unwrap_err(), "plan_outdated");
    let plan = pc.plan().unwrap();
    assert!(plan.findings[0].selected, "{:?}", plan.findings[0]);
    assert!(pc.page.state().restore.current_plan().is_ok());
}

/// The installation waits until it is stopped, as winget does.
#[test]
fn an_installation_is_stopped() {
    let pc = Pc::new(
        Arc::default(),
        Arc::new(|_, _, events, cancel| {
            Box::pin(async move {
                let id = "Valve.Steam".to_owned();
                let stage = InstallStage::Downloading;
                events.send(Event::ProgramInstall { id, stage }).unwrap();
                cancel.cancelled().await;
                let programs = [("Valve.Steam", "cancelled"), ("Git.Git", "not_tried")];
                Ok(restore_report("cancelled", "cancelled", &programs))
            })
        }),
    );
    pc.plan().unwrap();
    let job = pc.install(&["Valve.Steam", "Git.Git"]).unwrap();
    pc.page.until(|(name, _)| *name == "sk://event");
    // What a reloaded page sees.
    let programs = json!([
        { "id": "Valve.Steam", "stage": "downloading" },
        { "id": "Git.Git", "stage": null },
    ]);
    let installing = json!({ "job": job, "programs": programs });
    assert_eq!(pc.state()["installing"], installing);
    assert_eq!(pc.plan().unwrap_err(), "busy");
    assert_eq!(pc.install(&["Git.Git"]).unwrap_err(), "busy");
    let closed = block_on(restore_close(pc.page.state()));
    assert_eq!(closed.unwrap_err().code, "busy");

    pc.page.state().jobs.cancel(job);
    let events = pc.page.until_end(job);
    let (result, end) = result_of(&events);
    assert_eq!(
        (&result["outcome"], &end["outcome"]),
        (&json!("cancelled"), &json!("cancelled"))
    );
    assert_eq!(result["programs"][1]["result"], "not_tried");
    assert_eq!(pc.state()["install_started"], true, "a part may be there");
    assert_eq!(pc.install(&["Git.Git"]).unwrap_err(), "plan_outdated");
}

#[test]
fn an_installation_that_fails() {
    let answers = Mutex::new(vec![
        Err(RestoreError::Io {
            path: "backup".into(),
            source: std::io::ErrorKind::NotFound.into(),
        }),
        Ok(restore_report(
            "finished",
            "unavailable",
            &[("Git.Git", "not_tried")],
        )),
    ]);
    let pc = Pc::new(
        Arc::default(),
        quick(move |_| answers.lock().unwrap().pop().unwrap()),
    );
    for code in ["winget_missing", "restore_backup_gone"] {
        pc.plan().unwrap();
        let job = pc.install(&["Git.Git"]).unwrap();
        let events = pc.page.until_end(job);
        let (result, end) = result_of(&events);
        assert_eq!(result["outcome"], "failed");
        assert_eq!(result["error"]["code"], code);
        assert_eq!(result["programs"][0]["result"], "not_tried");
        assert_eq!(
            (&end["outcome"], &end["error"]["code"]),
            (&json!("error"), &json!(code))
        );
    }
}

/// Nothing may keep the backup busy forever.
#[test]
fn a_crash_ends_the_installation() {
    let pc = Pc::new(Arc::default(), quick(|_| panic!("made up")));
    pc.plan().unwrap();
    let job = pc.install(&["Git.Git"]).unwrap();
    let events = pc.page.until_end(job);
    assert_eq!(events.last().unwrap().1["error"]["code"], "scan_internal");
    let state = pc.state();
    assert_eq!(state["installing"], Value::Null);
    assert_eq!(state["installed"], Value::Null);
    assert_eq!(state["install_started"], true);
    assert_eq!(pc.install(&["Git.Git"]).unwrap_err(), "plan_outdated");
    assert!(pc.plan().is_ok());
}
