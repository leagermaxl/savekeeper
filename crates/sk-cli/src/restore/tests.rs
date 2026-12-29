//! `restore` with a fake computer in a temporary folder. winget, `netsh` and `pnputil` are never
//! started: the programs are declined, and the elevation broker is a mock.

mod claims;
mod saved;

use std::cell::{Cell, RefCell};
use std::fs;
use std::time::Duration;

use async_trait::async_trait;
use sk_core::env::KnownFolder;
use sk_core::events::{Event, EventSink, LogLevel};
use sk_core::registry::MemRegistry;
use sk_core::win::elevation::{
    ElevatedOutcome, ElevatedTask, ElevationBroker, ElevationError, MockBroker,
};
use tempfile::TempDir;

use super::*;
use saved::{snapshot, Saved};

const ONE: &str = "3fa2c9e01b7d44aa";
const TWO: &str = "91bd0f7e2c3a1188";
const THREE: &str = "0123456789abcdef";

const FILES: ApplySteps = ApplySteps {
    programs: false,
    files: true,
    registry: false,
    wifi: false,
    drivers: false,
};
const DRIVERS: ApplySteps = ApplySteps {
    files: false,
    drivers: true,
    ..FILES
};

struct Pc {
    dir: TempDir,
    env: Environment,
    saved: Saved,
    elevation: Arc<dyn ElevationBroker>,
    strategy: ConflictStrategy,
    verify: bool,
    stop: Stop,
    /// Lines on standard output and standard error.
    out: RefCell<Vec<String>>,
    err: RefCell<Vec<String>>,
}

impl Pc {
    fn new() -> Self {
        let dir = saved::temp();
        let env = Environment::fake(&dir.path().join("pc"));
        for folder in env.known_folders.values() {
            fs::create_dir_all(folder).unwrap();
        }
        let saved = Saved::new(dir.path().join("backup"), &env);
        Self {
            dir,
            env,
            saved,
            elevation: Arc::new(MockBroker::new()),
            strategy: ConflictStrategy::Skip,
            verify: false,
            stop: Stop::default(),
            out: RefCell::default(),
            err: RefCell::default(),
        }
    }

    /// With the files `a.txt` and `b.txt` of a game.
    fn with_game() -> Self {
        let mut pc = Self::new();
        let files = [("a.txt", "saved a"), ("b.txt", "saved b")];
        pc.saved.files(ONE, "Game", r"{DOCUMENTS}\Game", &files);
        pc
    }

    /// With one driver.
    fn with_drivers(elevation: Arc<dyn ElevationBroker>) -> Self {
        let mut pc = Self::new();
        let files = [("a/a.inf", "driver")];
        pc.saved.export(TWO, "drivers", "complete", &files);
        pc.elevation = elevation;
        pc
    }

    fn at(&self, name: &str) -> PathBuf {
        let documents = self.env.known_folder(KnownFolder::Documents).unwrap();
        documents.join("Game").join(name)
    }

    fn put(&self, name: &str, content: &str) {
        fs::create_dir_all(self.at("")).unwrap();
        fs::write(self.at(name), content).unwrap();
    }

    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    /// Runs the command for `steps`. The programs of the backup are declined.
    async fn run(&self, steps: ApplySteps, is_dry: bool) -> anyhow::Result<Status> {
        let asked = Cell::new(0);
        let result = self.run_with(steps, is_dry, &asked).await;
        assert_eq!(asked.get(), 0, "programs");
        result
    }

    async fn run_with(
        &self,
        steps: ApplySteps,
        is_dry: bool,
        asked: &Cell<usize>,
    ) -> anyhow::Result<Status> {
        self.out.borrow_mut().clear();
        self.err.borrow_mut().clear();
        let ask = |_| async { panic!("not encrypted") };
        let backup = open(self.saved.finish(), &Stop::default(), ask).await?;
        let session = Session {
            job: RestoreJob::new(self.data(), self.env.clone())
                .with_registry(Arc::new(MemRegistry::new()))
                .with_elevation(Arc::clone(&self.elevation))
                .with_processes(Vec::new),
            data_dir: self.data(),
            backup: backup.unwrap(),
            steps,
            strategy: self.strategy,
            verify: self.verify,
            stop: self.stop.clone(),
            out: &|line| self.out.borrow_mut().push(line.to_owned()),
            err: &|line| self.err.borrow_mut().push(line.to_owned()),
        };
        if is_dry {
            return session.dry_run().await;
        }
        let ask = |count, _| {
            asked.set(count);
            async { Ok(false) }
        };
        session.restore(ask).await
    }

    fn told(&self) -> String {
        self.err.borrow().join("\n")
    }

    /// The report whose path is on standard output.
    fn report(&self) -> serde_json::Value {
        let [path] = &self.out.borrow()[..] else {
            panic!("not one path: {:?}", self.out);
        };
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }
}

#[tokio::test]
async fn a_dry_run_shows_the_plan_and_changes_nothing() {
    let mut pc = Pc::with_game();
    pc.put("a.txt", "mine");
    pc.saved
        .files(TWO, "Lost", r"{STEAM}\userdata", &[("c", "c")]);
    pc.saved
        .export(THREE, "hosts", "complete", &[("hosts", "x")]);
    pc.saved.finish();
    let before = snapshot(pc.dir.path());
    let status = pc.run(FILES, true).await.unwrap();
    assert_eq!(status, Status::Warnings);
    // Only the manifest is written again, by the test.
    let after = snapshot(pc.dir.path());
    let names = |all: &[(PathBuf, _, _)]| all.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(&after), names(&before));
    assert_eq!(fs::read(pc.at("a.txt")).unwrap(), b"mine");
    assert!(!pc.data().exists() && !pc.at("b.txt").exists());
    assert!(pc.err.borrow().is_empty());

    let text = pc.out.borrow().join("\n");
    for expected in [
        format!(
            "\"Game\" -> {}",
            pc.at("").parent().unwrap().join("Game").display()
        ),
        "1 to write, 7 B; 1 new; 1 NOT written".to_owned(),
        format!(
            "exists: {} (newer here, or as old): stays",
            pc.at("a.txt").display()
        ),
        "\"Lost\" CANNOT be restored".to_owned(),
        format!("files/{TWO}"),
        "hosts (system/hosts)".to_owned(),
        "nothing is changed".to_owned(),
    ] {
        assert!(text.contains(&expected), "{expected}: {text}");
    }
}

#[tokio::test]
async fn files_come_back_and_what_exists_stays() {
    let pc = Pc::with_game();
    pc.put("a.txt", "mine");
    assert_eq!(pc.run(FILES, false).await.unwrap(), Status::Success);
    assert_eq!(fs::read(pc.at("a.txt")).unwrap(), b"mine");
    assert_eq!(fs::read(pc.at("b.txt")).unwrap(), b"saved b");
    assert_eq!(pc.report()["files"]["created"], 1);
    let told = pc.told();
    assert!(told.contains("1 written, 7 B"), "{told}");
    assert!(told.contains("Undo: possible"), "{told}");
    assert!(told.contains(".jsonl"), "{told}");

    // Once more: nothing to do.
    assert_eq!(pc.run(FILES, false).await.unwrap(), Status::Success);
    assert!(pc.told().contains("nothing was changed"));
}

#[tokio::test]
async fn a_replaced_file_is_kept_and_its_folder_is_named() {
    let mut pc = Pc::with_game();
    pc.put("a.txt", "mine");
    pc.strategy = ConflictStrategy::Overwrite;
    assert_eq!(pc.run(FILES, false).await.unwrap(), Status::Success);
    assert_eq!(fs::read(pc.at("a.txt")).unwrap(), b"saved a");
    let told = pc.told();
    let line = told
        .lines()
        .find_map(|l| l.strip_prefix("The replaced files are in "));
    let folder = Path::new(line.unwrap());
    // In the fake profile, by its real path.
    assert!(folder.starts_with(pc.dir.path()), "{told}");
    let files = snapshot(folder);
    assert!(files
        .iter()
        .any(|(_, content, _)| content.as_deref() == Some(b"mine")));
}

/// Something is asked for that cannot be done: not a success.
#[tokio::test]
async fn what_is_not_restored_is_not_a_success() {
    let mut pc = Pc::with_game();
    let damaged = pc.saved.path.join(format!("files/{ONE}/a.txt"));
    fs::write(damaged, "Saved a").unwrap();
    assert_eq!(pc.run(FILES, false).await.unwrap(), Status::Warnings);
    assert!(pc.told().contains("damaged in the backup"), "{}", pc.told());
    assert!(!pc.at("a.txt").exists() && pc.at("b.txt").exists());

    // Saved only in part, which the plan does not know.
    let mut pc2 = Pc::with_game();
    pc2.saved.manifest["findings"][0]["status"] = "partial".into();
    for is_dry in [true, false] {
        assert_eq!(pc2.run(FILES, is_dry).await.unwrap(), Status::Warnings);
    }
    assert!(pc2.told().contains("\"Game\" is not saved completely"));
    pc2.saved.manifest["findings"][0]["status"] = "complete".into();
    pc2.saved.manifest["status"] = "incomplete".into();
    assert_eq!(pc2.run(FILES, false).await.unwrap(), Status::Warnings);

    // There was nothing to save.
    let mut empty = Pc::new();
    empty.saved.files(ONE, "Empty", r"{STEAM}\x", &[]);
    empty.saved.manifest["findings"][0]["status"] = "skipped".into();
    for is_dry in [true, false] {
        assert_eq!(empty.run(FILES, is_dry).await.unwrap(), Status::Success);
    }
    assert!(empty.told().contains("\"Empty\": nothing was saved"));

    // A folder is in the place of the file.
    pc = Pc::with_game();
    fs::create_dir_all(pc.at("a.txt")).unwrap();
    pc.strategy = ConflictStrategy::Overwrite;
    for is_dry in [true, false] {
        assert_eq!(pc.run(FILES, is_dry).await.unwrap(), Status::Warnings);
    }
}

/// The other computer had none: a note, not a failure. netsh is not started without a network.
#[tokio::test]
async fn an_export_that_was_not_possible_is_a_note() {
    for (status, expected) in [
        ("unavailable", Status::Success),
        ("failed", Status::Warnings),
        ("elevation_denied", Status::Warnings),
    ] {
        let mut pc = Pc::new();
        for (id, exporter) in [(ONE, "winget"), (TWO, "wifi"), (THREE, "drivers")] {
            pc.saved.export(id, exporter, status, &[]);
        }
        let steps = ApplySteps {
            programs: true,
            wifi: true,
            ..DRIVERS
        };
        assert_eq!(pc.run(steps, true).await.unwrap(), expected, "{status}");
        let steps = ApplySteps {
            programs: false,
            ..steps
        };
        assert_eq!(pc.run(steps, false).await.unwrap(), expected, "{status}");
        assert_eq!(pc.report()["steps"]["wifi"], "not_saved");
        let reason = &pc.report()["not_restored"][0]["not_saved_reason"];
        assert_eq!(reason, status);
        assert!(pc.told().contains("not in the backup: "), "{}", pc.told());
    }
}

/// FR-13-10: without a "yes" nothing is installed, and the other steps do not run either.
#[tokio::test]
async fn declined_programs_end_the_restore() {
    let mut pc = Pc::with_game();
    let list = r#"{"Sources":[{"Packages":[{"PackageIdentifier":"Git.Git"},
        {"PackageIdentifier":"Nobody.Has-This"}],"SourceDetails":{"Name":"winget"}}]}"#;
    let files = [("winget.json", list)];
    pc.saved.export(TWO, "winget", "complete", &files);
    let steps = ApplySteps {
        programs: true,
        ..FILES
    };
    let asked = Cell::new(0);
    let status = pc.run_with(steps, false, &asked).await.unwrap();
    assert_eq!((status, asked.get()), (Status::Cancelled, 2));
    let told = pc.told();
    assert!(told.contains("    Git.Git\n    Nobody.Has-This"), "{told}");
    assert!(!pc.at("b.txt").exists() && !pc.data().exists());

    // The dry run says that there are two plans.
    assert_eq!(pc.run(steps, true).await.unwrap(), Status::Success);
    let text = pc.out.borrow().join("\n");
    assert!(text.contains("planned again"), "{text}");
    // Unless asked for, the programs are only named.
    assert_eq!(pc.run(FILES, true).await.unwrap(), Status::Success);
    let text = pc.out.borrow().join("\n");
    assert!(
        text.contains("--steps does not name it: programs"),
        "{text}"
    );
    assert!(!text.contains("Git.Git"));
}

#[tokio::test]
async fn refused_rights_are_a_warning() {
    let denied = MockBroker::new().with_result(Err(ElevationError::Denied));
    let pc = Pc::with_drivers(Arc::new(denied));
    assert_eq!(pc.run(DRIVERS, false).await.unwrap(), Status::Warnings);
    assert_eq!(pc.report()["steps"]["drivers"], "elevation_denied");
    let told = pc.told();
    assert!(
        told.contains("administrator rights were not given"),
        "{told}"
    );
    assert!(told.contains("nothing was changed"), "{told}");
}

#[tokio::test]
async fn drivers_that_need_a_restart_say_so() {
    let outcome = ElevatedOutcome {
        exit_code: 3010,
        ..Default::default()
    };
    let pc = Pc::with_drivers(Arc::new(MockBroker::new().with_result(Ok(outcome))));
    assert_eq!(pc.run(DRIVERS, false).await.unwrap(), Status::Success);
    let told = pc.told();
    assert!(told.contains("Restart the computer"), "{told}");
    assert!(told.contains("not possible for programs"), "{told}");
}

/// Runs until it is cancelled, or for ever.
struct Endless {
    stop: Stop,
    is_hung: bool,
}

#[async_trait]
impl ElevationBroker for Endless {
    async fn run(
        &self,
        _: ElevatedTask,
        _: EventSink,
        cancel: CancellationToken,
    ) -> Result<ElevatedOutcome, ElevationError> {
        // Ctrl+C, and once more.
        self.stop.cancel.cancel();
        if self.is_hung {
            self.stop.force.cancel();
            std::future::pending::<()>().await;
        }
        cancel.cancelled().await;
        Err(ElevationError::Cancelled)
    }
}

#[test]
fn ctrl_c_cancels_and_a_second_one_does_not_wait() {
    for is_hung in [false, true] {
        let stop = Stop::default();
        let broker = Endless {
            stop: stop.clone(),
            is_hung,
        };
        let mut pc = Pc::with_drivers(Arc::new(broker));
        pc.stop = stop;
        // As `main` does: a runtime that waits for the hung work would hang here.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let run = async {
            let run = pc.run(DRIVERS, false);
            tokio::time::timeout(Duration::from_secs(120), run).await
        };
        let status = runtime.block_on(run).unwrap().unwrap();
        runtime.shutdown_background();
        assert_eq!(status, Status::Cancelled);
        let told = pc.told();
        if is_hung {
            assert!(
                told.contains("stopped; the restore is not finished"),
                "{told}"
            );
            assert!(pc.out.borrow().is_empty());
        } else {
            assert_eq!(pc.report()["status"], "cancelled");
            assert!(told.contains("cancelled; what is done stays"), "{told}");
        }
    }
}

#[tokio::test]
async fn a_cancelled_plan_changes_nothing() {
    let pc = Pc::with_game();
    pc.stop.cancel.cancel();
    assert_eq!(pc.run(FILES, false).await.unwrap(), Status::Cancelled);
    assert!(!pc.at("").exists() && !pc.data().exists());
}

/// A journal that cannot be written: an error, and no file is touched.
#[tokio::test]
async fn without_a_journal_nothing_is_restored() {
    let pc = Pc::with_game();
    fs::write(pc.data(), "a file in the place of the folder").unwrap();
    let error = pc.run(FILES, false).await.unwrap_err().to_string();
    assert!(error.contains("restore journal"), "{error}");
    assert!(!pc.at("").exists());
}

#[tokio::test]
async fn texts_of_the_backup_carry_no_control_characters() {
    let mut pc = Pc::new();
    let evil = "Game\u{1b}[2J\u{202e}\r\nerror: \u{9b}31m";
    pc.saved.files(ONE, evil, r"{STEAM}\x", &[("a", "a")]);
    pc.saved
        .files(TWO, evil, r"{DOCUMENTS}\Game", &[("a.txt", "a")]);
    pc.saved.manifest["app_version"] = evil.into();
    pc.saved.export(THREE, "hosts", "complete", &[]);
    pc.saved.manifest["findings"][2]["title"] = evil.into();
    for is_dry in [true, false] {
        assert_eq!(pc.run(FILES, is_dry).await.unwrap(), Status::Warnings);
        let (out, err) = (pc.out.borrow(), pc.err.borrow());
        let lines = out.iter().chain(err.iter());
        assert!(lines.clone().any(|line| line.contains("Game\u{fffd}[2J")));
        for line in lines {
            let is_bad = |c: char| c.is_control() || c == '\u{202e}';
            assert!(!line.contains(is_bad), "{line:?}");
        }
    }
    let event = Event::Log {
        level: LogLevel::Info,
        message: evil.to_owned(),
    };
    let Event::Log { message, .. } = clean_event(event) else {
        panic!("another event");
    };
    assert!(!message.contains(char::is_control));
    assert_eq!(clean("Игра 🎮 \"é\""), "Игра 🎮 \"é\"");
}

/// Three tries, but only for a person.
#[tokio::test]
async fn a_backup_that_cannot_be_opened_is_an_error() {
    let dir = saved::temp();
    let ask = |_| async { panic!("not encrypted") };
    let missing = dir.path().join("no.zip");
    assert!(open(missing, &Stop::default(), ask).await.is_err());
    let other = dir.path().join("other.zip");
    fs::write(&other, "text").unwrap();
    let error = open(other, &Stop::default(), ask).await.unwrap_err();
    assert!(error.to_string().contains("is not a backup"), "{error}");
}
