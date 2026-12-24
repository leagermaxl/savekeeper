//! Export through the staging folder (SPEC-14 §4.5.3) without administrator rights: the
//! staging folder is in a temporary folder, `cmd.exe` stands in for `pnputil`.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use super::exec::{export, TaskError, Tool};
use super::guard::{open_exact_file, MARKER};
use super::guard_tests::{junction, Temp};
use super::os::{is_impersonating, windows_dir, Caller};
use super::staging::{copy_as, CopyError, Note, Staging};
use super::task::Refusal;
use super::watchdog::Cleanup;
use super::ElevatedOutcome;
use crate::win::system::token_info;
use crate::CancellationToken;

const OUT: &str = r"S-1.partial\system\drivers";

/// The descriptor of production with the test user in place of Administrators.
fn sddl() -> String {
    let sid = token_info().1.unwrap();
    format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)")
}

fn staging(temp: &Temp) -> (Staging, UnboundedReceiver<Note>) {
    let (notes, received) = unbounded_channel();
    let path = temp.path.join("staging");
    (
        Staging::create_at(path, &sddl(), &Cleanup::default(), notes).unwrap(),
        received,
    )
}

/// Writes a file into the staging folder as `pnputil` would.
fn put(staging: &Staging, relative: &str, content: &[u8]) {
    let path = staging.path().join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// `cmd /C <words>`; the paths of the tests have no spaces.
fn cmd(words: &[&str]) -> Tool {
    let args = ["/D", "/C"].iter().chain(words).map(OsString::from);
    Tool {
        name: "cmd.exe",
        args: args.collect(),
        timeout: Duration::from_secs(60),
    }
}

/// `pnputil` that exports one package with one file and exits with `code`.
fn fake_pnputil(staging: &Staging, code: &str) -> Tool {
    let dir = staging.path().join("pkg");
    let (dir, file) = (dir.to_str().unwrap(), dir.join("a.inf"));
    let file = file.to_str().unwrap();
    cmd(&[
        "mkdir", dir, "&", "echo", "driver>", file, "&", "echo", "done", "&", "exit", code,
    ])
}

/// The parts of [`ElevatedTask::FakeExport`](super::ElevatedTask): the copy opens `stuck`
/// as the caller before every file.
pub(super) fn fake_export(
    path: &Path,
    stuck: &Path,
    caller: &Arc<Caller>,
    cleanup: &Cleanup,
    notes: &UnboundedSender<Note>,
) -> (Staging, Tool, impl FnMut(&Path) + Send + 'static) {
    let staging = Staging::create_at(path.to_owned(), &sddl(), cleanup, notes.clone()).unwrap();
    let tool = fake_pnputil(&staging, "0");
    let (caller, stuck) = (Arc::clone(caller), stuck.to_owned());
    let open = move |_: &Path| {
        let _ = open_exact_file(&caller, &stuck);
    };
    (staging, tool, open)
}

/// The whole export into `out_dir`; the staging folder must be gone afterwards.
async fn run(
    temp: &Temp,
    caller: &Arc<Caller>,
    make: impl FnOnce(&Staging) -> Tool,
    stop: &CancellationToken,
) -> Result<ElevatedOutcome, TaskError> {
    let out_dir = temp.dir(OUT);
    let prepared = temp.export(&out_dir).unwrap();
    let (staging, _received) = staging(temp);
    let path = staging.path().to_path_buf();
    let tool = make(&staging);
    let (notes, _other) = unbounded_channel();
    let result = export(prepared, staging, tool, caller, stop, notes, |_| {}).await;
    assert!(!path.exists(), "staging left after {result:?}");
    assert!(!out_dir.join(MARKER).exists());
    assert!(!is_impersonating());
    result
}

#[tokio::test]
async fn files_are_exported_through_staging() {
    let temp = Temp::new();
    let stop = CancellationToken::new();
    for (code, exit_code) in [("0", 0), ("5", 5)] {
        let outcome = run(&temp, &temp.caller, |s| fake_pnputil(s, code), &stop)
            .await
            .unwrap();
        let file = temp.path.join(OUT).join(r"pkg\a.inf");
        assert_eq!(outcome.files, std::slice::from_ref(&file));
        assert_eq!(outcome.exit_code, exit_code);
        assert!(outcome.stdout_tail.contains("done"));
        assert!(fs::read_to_string(&file).unwrap().starts_with("driver"));
        assert!(!file.parent().unwrap().join(MARKER).exists());
        fs::rename(temp.path.join(OUT), temp.path.join(format!("done{code}"))).unwrap();
    }
}

#[tokio::test]
async fn staging_is_removed_after_failure_and_cancel() {
    let temp = Temp::new();
    let stop = CancellationToken::new();
    let failed = run(&temp, &temp.caller, |_| cmd(&["exit", "5"]), &stop).await;
    assert!(matches!(failed, Err(TaskError::Failed(text)) if text.contains("code 5")));

    // Nothing to export is not an error.
    let empty = run(&temp, &temp.caller, |_| cmd(&["exit", "0"]), &stop).await;
    assert_eq!(empty.unwrap().files, Vec::<PathBuf>::new());

    let hang = |staging: &Staging| {
        put(staging, r"pkg\a.inf", b"x");
        cmd(&["ping", "-n", "60", "127.0.0.1"])
    };
    let cancel = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        stop.cancel();
    };
    let (cancelled, ()) = tokio::join!(run(&temp, &temp.caller, hang, &stop), cancel);
    assert_eq!(cancelled, Err(TaskError::Cancelled));
    assert_eq!(fs::read_dir(temp.path.join(OUT)).unwrap().count(), 0);
}

#[tokio::test]
async fn dropping_the_export_removes_staging() {
    let temp = Temp::new();
    let prepared = temp.export(temp.dir(OUT)).unwrap();
    let (staging, _received) = staging(&temp);
    let path = staging.path().to_path_buf();
    let (notes, _other) = unbounded_channel();
    let stop = CancellationToken::new();
    let tool = cmd(&["ping", "-n", "60", "127.0.0.1"]);
    let run = export(prepared, staging, tool, &temp.caller, &stop, notes, |_| {});
    let result = tokio::time::timeout(Duration::from_millis(300), run).await;
    assert!(result.is_err());
    assert!(!path.exists());
}

#[tokio::test]
async fn no_copy_without_impersonation() {
    let temp = Temp::new();
    let powerless = Arc::new(Caller::without_impersonation().unwrap());
    assert!(powerless.run_as(|| Ok(())).is_err());
    assert!(!is_impersonating());
    let stop = CancellationToken::new();
    let result = run(&temp, &powerless, |s| fake_pnputil(s, "0"), &stop).await;
    assert!(matches!(result, Err(TaskError::Failed(_))), "{result:?}");
    assert_eq!(fs::read_dir(temp.path.join(OUT)).unwrap().count(), 0);
}

#[test]
fn impersonation_always_ends() {
    let caller = Caller::current().unwrap();
    assert!(!is_impersonating());
    assert!(caller.run_as(|| Ok(is_impersonating())).unwrap());
    assert!(!is_impersonating());
    let failed = caller.run_as(|| Err::<(), _>(std::io::ErrorKind::Other.into()));
    assert!(failed.is_err());
    assert!(!is_impersonating());
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = caller.run_as(|| -> std::io::Result<()> { panic!("expected by the test") });
    }));
    assert!(panicked.is_err());
    assert!(!is_impersonating());
}

/// A prepared export folder and a staging folder with two packages of two files.
struct World {
    /// First, so that it is removed before the folder it is in.
    staging: Staging,
    temp: Temp,
    out_dir: PathBuf,
    target: PathBuf,
}

impl World {
    fn new() -> Self {
        let temp = Temp::new();
        let (staging, _received) = staging(&temp);
        for file in [r"p1\a", r"p1\sub\b", r"p2\a", r"p2\b"] {
            put(&staging, file, b"content");
        }
        Self {
            out_dir: temp.dir(OUT),
            target: temp.dir("target"),
            temp,
            staging,
        }
    }

    fn copy(&self, on_step: &mut dyn FnMut(&Path)) -> Result<Vec<PathBuf>, CopyError> {
        self.copy_until(&CancellationToken::new(), on_step)
    }

    fn copy_until(
        &self,
        stop: &CancellationToken,
        on_step: &mut dyn FnMut(&Path),
    ) -> Result<Vec<PathBuf>, CopyError> {
        let from = self.staging.path();
        let result = copy_as(&self.temp.caller, from, &self.out_dir, stop, on_step);
        assert!(!is_impersonating());
        // Whatever happened, nothing went through a link.
        assert_eq!(fs::read_dir(&self.target).unwrap().count(), 0);
        result
    }
}

fn failure<T: std::fmt::Debug>(result: Result<T, CopyError>) -> String {
    match result {
        Err(CopyError::Failed(text)) => text,
        other => panic!("not a failure: {other:?}"),
    }
}

/// `ERROR_ALREADY_EXISTS` of a folder, `ERROR_FILE_EXISTS` of a file.
const DIR_EXISTS: &str = "the folder cannot be opened by the caller: os error 183";
const FILE_EXISTS: &str = "the folder cannot be opened by the caller: os error 80";

#[test]
fn copy_keeps_the_tree() {
    let world = World::new();
    let files = world.copy(&mut |_| {}).unwrap();
    let expected = [r"p1\a", r"p1\sub\b", r"p2\a", r"p2\b"].map(|f| world.out_dir.join(f));
    assert_eq!(files, expected);
    for file in files {
        assert_eq!(fs::read(file).unwrap(), b"content");
    }
    assert_eq!(world.staging.count_dirs(), 2);
}

#[test]
fn junction_planted_before_the_copy_stops_it() {
    let world = World::new();
    let _held = world.temp.export(&world.out_dir).unwrap();
    junction(&world.out_dir.join("p1"), &world.target);
    assert_eq!(failure(world.copy(&mut |_| {})), DIR_EXISTS);
}

#[test]
fn junction_planted_during_the_copy_stops_it() {
    let world = World::new();
    let _held = world.temp.export(&world.out_dir).unwrap();
    let mut planted = false;
    let result = world.copy(&mut |file| {
        if !planted {
            planted = true;
            // The folder being written cannot be moved away or replaced.
            let current = file.parent().unwrap();
            assert!(fs::rename(current, world.temp.path.join("moved")).is_err());
            assert!(fs::remove_dir(current).is_err());
            // The next one does not exist yet.
            junction(&world.out_dir.join("p2"), &world.target);
        }
    });
    assert!(planted);
    assert_eq!(failure(result), DIR_EXISTS);
}

#[test]
fn existing_files_are_not_overwritten() {
    let world = World::new();
    let mut existing = None;
    let result = world.copy(&mut |file| {
        if existing.is_none() {
            fs::write(file, b"mine").unwrap();
            existing = Some(file.to_path_buf());
        }
    });
    assert_eq!(failure(result), FILE_EXISTS);
    assert_eq!(fs::read(existing.unwrap()).unwrap(), b"mine");
}

#[test]
fn link_in_staging_is_an_error() {
    let world = World::new();
    junction(&world.staging.path().join("a"), &world.target);
    let text = failure(world.copy(&mut |_| {}));
    assert_eq!(text, "a link in the staging folder");
}

#[test]
fn cancel_stops_the_copy_between_two_pieces() {
    let world = World::new();
    // Three pieces, first in the order of names.
    put(&world.staging, r"p0\big", &vec![1; 3 * 1024 * 1024]);
    let stop = CancellationToken::new();
    let mut steps = 0;
    let result = world.copy_until(&stop, &mut |_| {
        steps += 1;
        if steps == 2 {
            stop.cancel();
        }
    });
    assert!(matches!(result, Err(CopyError::Stopped)), "{result:?}");
    assert_eq!(steps, 2);
    let size = fs::metadata(world.out_dir.join(r"p0\big")).unwrap().len();
    assert_eq!(size, 1024 * 1024);
}

#[test]
fn staging_must_be_new() {
    let temp = Temp::new();
    let path = temp.dir("staging");
    temp.file(r"staging\mine");
    let (notes, _received) = unbounded_channel();
    let result = Staging::create_at(path.clone(), &sddl(), &Cleanup::default(), notes.clone());
    assert_eq!(
        result.unwrap_err(),
        Refusal::Staging("os error 183".to_owned())
    );
    // Refused and left alone.
    assert!(path.join("mine").is_file());

    let link = temp.path.join("link");
    junction(&link, &path);
    assert!(Staging::create_at(link, &sddl(), &Cleanup::default(), notes).is_err());
    assert!(path.join("mine").is_file());
}

#[test]
fn staging_removal_does_not_follow_links() {
    let temp = Temp::new();
    let (staging, mut received) = staging(&temp);
    let path = staging.path().to_path_buf();
    let kept = temp.file(r"target\kept");
    junction(&path.join("link"), kept.parent().unwrap());
    put(&staging, r"pkg\a", b"x");
    let mut read_only = fs::metadata(path.join(r"pkg\a")).unwrap().permissions();
    read_only.set_readonly(true);
    fs::set_permissions(path.join(r"pkg\a"), read_only).unwrap();
    // Nobody can move the folder while it is in use.
    assert!(fs::rename(&path, temp.path.join("moved")).is_err());
    drop(staging);
    assert!(!path.exists());
    assert!(kept.is_file());
    assert!(received.try_recv().is_err());
}

#[test]
fn failed_removal_is_logged() {
    let temp = Temp::new();
    let (staging, mut received) = staging(&temp);
    put(&staging, "open", b"x");
    // Without FILE_SHARE_DELETE.
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(staging.path().join("open"))
            .unwrap()
    };
    drop(staging);
    match received.try_recv() {
        Ok(Note::Log(text)) => assert!(text.contains("left behind"), "{text}"),
        other => panic!("{other:?}"),
    }
    drop(held);
}

/// The rights of a folder and of a file inside it, as `icacls` shows them.
fn rights(path: &Path) -> Vec<String> {
    let output = Command::new("icacls").arg(path).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let entries = text.split_whitespace().filter(|word| word.contains(":("));
    entries.map(str::to_owned).collect()
}

#[test]
fn staging_rights_are_not_inherited_from_the_parent() {
    let temp = Temp::new();
    let (staging, _received) = staging(&temp);
    put(&staging, "file", b"x");
    let own = rights(staging.path());
    assert_eq!(own.len(), 2, "{own:?}");
    assert!(own.iter().all(|entry| entry.ends_with(":(OI)(CI)(F)")));
    let file = rights(&staging.path().join("file"));
    assert_eq!(file.len(), 2, "{file:?}");
    assert!(file.iter().all(|entry| entry.ends_with(":(I)(F)")));
}

/// The descriptor of production. Its owner can be set only with administrator rights;
/// then the real place is tried too, otherwise it must fail and leave nothing.
#[test]
fn production_staging_is_for_administrators() {
    let (notes, _received) = unbounded_channel();
    let elevated = token_info().0;
    match Staging::create(&Cleanup::default(), notes) {
        Ok(staging) => {
            assert!(elevated);
            let path = staging.path().to_path_buf();
            assert!(path.starts_with(windows_dir().unwrap().join("Temp")));
            assert_eq!(rights(&path).len(), 2);
            drop(staging);
            assert!(!path.exists());
        }
        Err(refusal) => {
            assert!(!elevated, "{refusal}");
            // ERROR_INVALID_OWNER.
            assert_eq!(refusal, Refusal::Staging("os error 1307".to_owned()));
        }
    }
}
