//! Commands with saved scans in a temporary folder and a fake environment.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::task::{Context, Waker};

use serde_json::json;
use sk_core::config::DataDir;
use sk_core::env::Environment;
use sk_core::model::{Category, Finding, FindingId};
use sk_core::CancellationToken;
use sk_llm::EnvStore;
use tauri::async_runtime::block_on;
use tokio::sync::OnceCell;

use super::*;
use crate::commands::selection::{get_selection, update_selection, SelectionChange};
use crate::jobs::test_page::Page;
use crate::jobs::{JobError, JobKind, JobSpec};
use crate::progress::ScanProgress;
use crate::selection::recommended;
use crate::test_report::{finding, report};

#[path = "scan_busy_tests.rs"]
mod busy;

/// The user of the tests: a fake one, with a tag.
fn environment() -> Environment {
    Environment {
        user_name: "Secret Name".to_owned(),
        user_sid: Some("S-1-5-21-1".to_owned()),
        ..Environment::fake(Path::new("/fake"))
    }
}

struct Saved {
    page: Page,
    dir: tempfile::TempDir,
}

impl Saved {
    fn new() -> Self {
        Self::of(environment())
    }

    fn of(env: Environment) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let page = Page::new(state(dir.path(), env));
        Self { page, dir }
    }

    /// The program is closed and started again.
    fn restart(self) -> Self {
        self.page.state().selection_files.write_all();
        let page = Page::new(state(self.dir.path(), environment()));
        Self { page, ..self }
    }

    fn file(&self, id: Uuid, suffix: &str) -> PathBuf {
        let scans = self.dir.path().join("data/scans");
        std::fs::create_dir_all(&scans).unwrap();
        scans.join(format!("{id}{suffix}"))
    }

    /// Saves a scan of `owner` that ended at second `at`.
    fn put(&self, owner: &Environment, at: i64, findings: Vec<Finding>) -> ScanReport {
        let report = ScanReport {
            owner: owner.owner_tag(),
            finished_at: OffsetDateTime::from_unix_timestamp(at).unwrap(),
            ..report(findings)
        };
        let summary = ScanSummary {
            scan_id: report.scan_id,
            finished_at: report.finished_at,
            findings: u32::try_from(report.findings.len()).unwrap(),
            owner: report.owner.clone(),
        };
        let write = |suffix, json: Vec<u8>| {
            std::fs::write(self.file(report.scan_id, suffix), json).unwrap();
        };
        write(".json", serde_json::to_vec(&report).unwrap());
        write(".summary.json", serde_json::to_vec(&summary).unwrap());
        report
    }

    fn load(&self, id: Uuid) -> Result<(), CmdError> {
        block_on(load_scan(self.page.state(), id))
    }

    fn get(&self, id: Option<Uuid>) -> Result<Arc<ScanReport>, CmdError> {
        block_on(get_report(self.page.state(), id))
    }

    fn select(&self, finding: &Finding, selected: bool) {
        let id = finding.id.clone();
        let change = SelectionChange { id, selected };
        block_on(update_selection(self.page.state(), vec![change])).unwrap();
    }

    fn selected(&self) -> BTreeSet<FindingId> {
        block_on(get_selection(self.page.state())).unwrap().selected
    }

    fn listed(&self) -> Vec<Uuid> {
        let scans = block_on(list_recent_scans(self.page.state())).unwrap();
        scans.into_iter().map(|scan| scan.scan_id).collect()
    }
}

fn state(dir: &Path, env: Environment) -> AppState {
    let data = DataDir {
        root: dir.join("data"),
        config_path: dir.join("config.json"),
        portable: true,
    };
    AppState {
        env: OnceCell::new_with(Some(Arc::new(env))),
        secrets: |_| Box::new(EnvStore::new()),
        ..AppState::new(Ok(data), None)
    }
}

/// A recommended finding and one that is not.
fn findings() -> (Finding, Finding) {
    let mut first = finding(r"{HOME}\first", Category::UserFiles);
    first.default_selected = true;
    (first, finding(r"{HOME}\second", Category::UserFiles))
}

fn code<T>(result: Result<T, CmdError>) -> String {
    result.err().map(|error| error.code).unwrap_or_default()
}

#[test]
fn own_scans_newest_first() {
    let saved = Saved::new();
    assert!(saved.listed().is_empty(), "no folder yet");
    let other = Environment {
        user_sid: Some("S-1-5-21-2".to_owned()),
        ..environment()
    };
    let old = saved.put(&environment(), 1, vec![]);
    let new = saved.put(&environment(), 2, vec![findings().0]);
    let foreign = saved.put(&other, 3, vec![]);
    let scans = block_on(list_recent_scans(saved.page.state())).unwrap();
    assert_eq!(
        serde_json::to_value(scans).unwrap(),
        json!([
            { "scan_id": new.scan_id, "finished_at": "1970-01-01T00:00:02Z", "findings": 1 },
            { "scan_id": old.scan_id, "finished_at": "1970-01-01T00:00:01Z", "findings": 0 },
        ])
    );

    // Somebody else's scan and one that never was look the same.
    for id in [foreign.scan_id, Uuid::nil()] {
        assert_eq!(code(saved.load(id)), "unknown_scan");
        assert_eq!(code(saved.get(Some(id))), "unknown_scan");
    }
    assert_eq!(code(saved.get(None)), "no_report");
}

#[test]
fn without_a_sid_or_a_data_folder_there_are_no_scans() {
    let nobody = Environment::fake(Path::new("/fake"));
    let saved = Saved::of(nobody.clone());
    let scan = saved.put(&nobody, 1, vec![]);
    assert!(saved.listed().is_empty());
    assert_eq!(code(saved.load(scan.scan_id)), "unknown_scan");

    let page = Page::new(AppState {
        env: OnceCell::new_with(Some(Arc::new(environment()))),
        ..AppState::new(Err(CmdError::new("no_data_dir")), None)
    });
    assert_eq!(block_on(list_recent_scans(page.state())), Ok(vec![]));
    let answer = block_on(load_scan(page.state(), scan.scan_id));
    assert_eq!(code(answer), "unknown_scan");
}

#[test]
fn a_scan_is_opened_with_the_selection_of_the_user() {
    let saved = Saved::new();
    let (first, second) = findings();
    let scan = saved.put(&environment(), 1, vec![first.clone(), second.clone()]);
    saved.load(scan.scan_id).unwrap();
    assert_eq!(*saved.get(None).unwrap(), scan);
    assert_eq!(
        saved.selected(),
        BTreeSet::from([first.id.clone()]),
        "the recommended one"
    );

    saved.select(&first, false);
    saved.select(&second, true);
    let saved = saved.restart();
    assert_eq!(code(saved.get(None)), "no_report");
    saved.load(scan.scan_id).unwrap();
    assert_eq!(saved.selected(), BTreeSet::from([second.id]));
}

/// Opening another scan and coming back at once, before anything is written.
#[test]
fn scans_do_not_mix_up_their_selections() {
    let saved = Saved::new();
    let (first, second) = findings();
    let both = || vec![first.clone(), second.clone()];
    let one = saved.put(&environment(), 1, both()).scan_id;
    let other = saved.put(&environment(), 2, both()).scan_id;

    saved.load(one).unwrap();
    saved.select(&first, false);
    saved.load(other).unwrap();
    assert_eq!(saved.selected(), BTreeSet::from([first.id.clone()]));
    saved.select(&second, true);
    saved.load(one).unwrap();
    assert_eq!(saved.selected(), BTreeSet::new());

    let saved = saved.restart();
    saved.load(one).unwrap();
    assert_eq!(saved.selected(), BTreeSet::new());
    saved.load(other).unwrap();
    assert_eq!(saved.selected().len(), 2);
}

/// Two clicks on one scan: the slower one must not bring back an old selection.
#[test]
fn a_scan_is_opened_with_what_was_selected_meanwhile() {
    let saved = Saved::new();
    let (first, _) = findings();
    let one = saved.put(&environment(), 1, vec![first.clone()]);
    let state = saved.page.state();
    let busy = block_on(state.loading.lock());
    let mut slow = pin!(load_scan(saved.page.state(), one.scan_id));
    let mut context = Context::from_waker(Waker::noop());
    assert!(slow.as_mut().poll(&mut context).is_pending());

    // What the faster click and the user do in the meantime.
    state.open_report(one.clone(), recommended(&one));
    saved.select(&first, false);
    state.open_report(report(vec![]), BTreeSet::new());
    drop(busy);
    block_on(slow).unwrap();
    assert_eq!(saved.get(None).unwrap().scan_id, one.scan_id);
    assert_eq!(saved.selected(), BTreeSet::new());
}

/// The report could not be saved, or a cleanup has removed it: what is open stays usable.
#[test]
fn the_open_scan_needs_no_file() {
    let saved = Saved::new();
    let (first, _) = findings();
    let open = report(vec![first.clone()]);
    let id = open.scan_id;
    saved.page.state().open_report(open, Default::default());
    saved.select(&first, true);
    saved.load(id).unwrap();
    assert_eq!(saved.selected(), BTreeSet::from([first.id]));
    assert_eq!(saved.get(Some(id)).unwrap().scan_id, id);
}

#[test]
fn looking_at_a_saved_report_does_not_open_it() {
    let saved = Saved::new();
    let one = saved.put(&environment(), 1, vec![]);
    let other = saved.put(&environment(), 2, vec![]);
    saved.load(one.scan_id).unwrap();
    assert_eq!(*saved.get(Some(other.scan_id)).unwrap(), other);
    assert_eq!(*saved.get(None).unwrap(), one);
}

#[test]
fn a_damaged_or_newer_report_is_not_opened_and_stays() {
    let saved = Saved::new();
    let open = saved.put(&environment(), 1, vec![]);
    saved.load(open.scan_id).unwrap();
    for json in ["{\"schema_version\": 1", "{\"schema_version\": 99}"] {
        let id = saved.put(&environment(), 2, vec![]).scan_id;
        let path = saved.file(id, ".json");
        std::fs::write(&path, json).unwrap();
        assert_eq!(code(saved.load(id)), "scan_unreadable");
        assert_eq!(code(saved.get(Some(id))), "scan_unreadable");
        assert_eq!(std::fs::read_to_string(path).unwrap(), json);
    }
    assert_eq!(saved.get(None).unwrap().scan_id, open.scan_id);
}

#[test]
fn start_info() {
    let saved = Saved::new();
    let mut config = Config::default();
    config.scan.extra_roots = vec!["D:\\Work".into(), "E:\\".into()];
    *saved.page.state().config.write().unwrap() = Arc::new(config);
    let info = block_on(get_start_info(saved.page.state())).unwrap();
    assert_eq!(info.system_drive, None, "the fake one has no letters");
    assert_eq!(
        serde_json::to_value(info).unwrap(),
        json!({
            "machine_name": "FAKE-PC",
            "user_name": "Secret Name",
            "is_elevated": false,
            "system_drive": null,
            "extra_roots": 2,
            "cloud_key": false,
            "data_dir_warning": null,
        })
    );
}

#[test]
fn start_info_has_the_warning_about_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(AppState {
        data_dir_warning: Some(DataDirWarning::InsideZip),
        ..state(dir.path(), environment())
    });
    let info = block_on(get_start_info(page.state())).unwrap();
    let json = serde_json::to_value(info).unwrap();
    assert_eq!(json["data_dir_warning"], "inside_zip");
}

#[test]
fn start_info_names_the_system_drive_and_the_cloud_key() {
    let mut env = environment();
    env.known_folders
        .insert(KnownFolder::WinDir, PathBuf::from("w:\\Windows"));
    let dir = tempfile::tempdir().unwrap();
    let page = Page::new(AppState {
        secrets: |cloud| {
            let store = EnvStore::for_cloud(cloud);
            Box::new(store.with_values([(cloud.api_key_env.clone(), "key")]))
        },
        ..state(dir.path(), env)
    });
    let info = block_on(get_start_info(page.state())).unwrap();
    assert_eq!(info.system_drive, Some('W'));
    assert!(info.cloud_key);
}

#[test]
fn drive_letters() {
    for (path, letter) in [
        ("C:\\Windows", Some('C')),
        ("\\\\?\\d:\\Windows", Some('D')),
        ("\\\\server\\share", None),
        ("/fake/Windows", None),
        ("", None),
    ] {
        assert_eq!(drive_letter(Path::new(path)), letter, "{path}");
    }
}

fn options(collectors: CollectorToggles) -> ScanOptionsDto {
    ScanOptionsDto {
        drives: vec!['D'],
        collectors,
        llm: LlmMode::Local,
    }
}

#[test]
fn options_of_a_scan() {
    let mut config = Config::default();
    config.scan.extra_roots = vec!["D:\\Work".into()];
    let collectors = CollectorToggles {
        games: false,
        ..CollectorToggles::default()
    };
    let scan = options(collectors).into_options(&config);
    let expected = ScanOptions {
        roots: vec!["D:\\Work".into()],
        collectors,
        llm: LlmMode::Local,
        max_depth: None,
        drives: Some(vec!['D']),
    };
    assert_eq!(scan, expected);
    // An empty list is not the default choice, which would be all internal drives.
    let none = ScanOptionsDto {
        drives: vec![],
        ..options(collectors)
    };
    assert_eq!(none.into_options(&config).drives, Some(vec![]));
}

/// Both refusals come before the pipeline: nothing is scanned here.
#[test]
fn a_scan_that_cannot_start() {
    let saved = Saved::new();
    let start = |collectors| {
        let app = saved.page.handle().clone();
        block_on(start_scan(app, saved.page.state(), options(collectors)))
    };
    let nothing = CollectorToggles {
        rules: false,
        games: false,
        system: false,
        heuristics: false,
    };
    assert_eq!(code(start(nothing)), "nothing_to_scan");

    let spec = JobSpec {
        kind: JobKind::Scan,
        progress: Some(ScanProgress::new(
            &ScanOptions::default(),
            std::time::Instant::now(),
        )),
        crashed: CmdError::new("scan_internal"),
    };
    let stop = CancellationToken::new();
    let stopped = stop.clone();
    let job = jobs::start(saved.page.handle(), spec, |_| async move {
        stopped.cancelled().await;
        Err(JobError::Cancelled)
    })
    .unwrap();
    assert_eq!(code(start(CollectorToggles::default())), "busy");
    stop.cancel();
    saved.page.until_end(job);
}

/// SPEC-11 §4.1: its error is kept only until then.
#[test]
fn a_failed_scan_is_forgotten_when_a_report_is_opened() {
    let saved = Saved::new();
    let scan = saved.put(&environment(), 1, vec![]).scan_id;
    let failed = || {
        let progress = ScanProgress::new(&ScanOptions::default(), std::time::Instant::now());
        let spec = JobSpec {
            kind: JobKind::Scan,
            progress: Some(progress),
            crashed: CmdError::new("scan_internal"),
        };
        let job = jobs::start(saved.page.handle(), spec, |_| async {
            Err(JobError::Failed(CmdError::new("scan_environment")))
        });
        saved.page.until_end(job.unwrap());
    };
    let shown = || {
        let state = saved.page.state();
        state.jobs.scan_progress(std::time::Instant::now())
    };
    // Also when it is the one that is open already.
    for _ in 0..2 {
        failed();
        assert_ne!(shown(), None);
        saved.load(scan).unwrap();
        assert_eq!(shown(), None);
    }
}
