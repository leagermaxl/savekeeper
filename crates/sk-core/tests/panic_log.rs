//! Panics in the log (SPEC-14 T-14-15), in processes of their own: a hook is one for the
//! whole process. Without the test harness, because it catches panics and runs tests outside
//! the main thread. The program starts itself once per case.

#![allow(clippy::unwrap_used)]

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use sk_core::env::{Environment, KnownFolder};
use sk_core::logging;
use time::OffsetDateTime;

const CASE: &str = "SK_TEST_PANIC_CASE";
const DIR: &str = "SK_TEST_PANIC_DIR";
/// Exit code of a case that got to its end.
const REACHED_END: i32 = 7;
/// Exit code of Rust after a panic in the main thread.
const PANICKED: i32 = 101;

fn main() {
    if let Ok(case) = std::env::var(CASE) {
        child(&case, Path::new(&std::env::var_os(DIR).unwrap()));
        return;
    }
    let main_thread = run("main", None, PANICKED);
    assert_eq!(main_thread.len(), 1, "{main_thread:?}");
    assert_record(&main_thread[0], "main");

    let other_thread = run("thread", None, REACHED_END);
    assert_eq!(other_thread.len(), 1, "{other_thread:?}");
    assert_record(&other_thread[0], "worker of <redacted>");

    // The panic is recorded whatever is asked of the log.
    let filtered = run("caught", Some("off"), REACHED_END);
    assert_eq!(filtered.len(), 1, "{filtered:?}");
    assert_record(&filtered[0], "main");

    let inside_log = run("inside-log", None, REACHED_END);
    assert_eq!(inside_log.len(), 1, "{inside_log:?}");
    assert_record(&inside_log[0], "main");

    // Like the test harness, for scripts that count the tests.
    println!("test result: ok. 4 passed; 0 failed; 0 ignored");
}

fn assert_record(line: &str, thread: &str) {
    assert!(line.contains(" ERROR panic: broken "), "{line}");
    assert!(line.contains("{HOME}"), "{line}");
    assert!(line.contains("panic_log.rs:"), "{line}");
    assert!(line.ends_with(&format!(" thread={thread}")), "{line}");
    assert!(!line.contains("maxim"), "{line}");
}

/// Runs a case; returns the records of panics in its only log file.
fn run(case: &str, filter: Option<&str>, code: i32) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .env(CASE, case)
        .env(DIR, dir.path())
        .env("RUST_BACKTRACE", "0")
        .env_remove("SK_LOG")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(filter) = filter {
        command.env("SK_LOG", filter);
    }
    let day = OffsetDateTime::now_utc().date();
    let mut child = command.spawn().unwrap();
    let started = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            panic!("{case}: the program hangs");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{case}: {stderr}");
    // The previous hook still works.
    assert!(stderr.contains("broken"), "{case}: {stderr}");

    let files: Vec<PathBuf> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    // The panic is in the file of the log itself, unless midnight has passed in between.
    let same_day = OffsetDateTime::now_utc().date() == day;
    assert!(files.len() == 1 || !same_day, "{case}: {files:?}");
    files
        .iter()
        .flat_map(|file| {
            let text = std::fs::read_to_string(file).unwrap();
            text.lines().map(str::to_owned).collect::<Vec<_>>()
        })
        .filter(|line| line.contains("broken"))
        .collect()
}

fn child(case: &str, logs_dir: &Path) {
    let home = PathBuf::from(if cfg!(windows) {
        r"C:\fake\Users\maxim"
    } else {
        "/fake/Users/maxim"
    });
    let mut env = Environment::fake(home.parent().unwrap());
    env.user_name = "maxim".to_owned();
    env.known_folders.insert(KnownFolder::Home, home.clone());

    let _log = logging::init(logs_dir, &env, None).unwrap();
    logging::log_panics(logs_dir, &env);
    match case {
        "main" => broken(&home),
        "thread" => {
            let thread = std::thread::Builder::new()
                .name("worker of maxim".to_owned())
                .spawn(move || broken(&home))
                .unwrap();
            assert!(thread.join().is_err());
        }
        "caught" => assert!(std::panic::catch_unwind(|| broken(&home)).is_err()),
        "inside-log" => {
            let log = || tracing::error!(value = ?Unprintable(&home), "being written");
            assert!(std::panic::catch_unwind(log).is_err());
        }
        _ => panic!("unknown case {case}"),
    }
    // Without destructors: the guard of the log does not write out what is left.
    std::process::exit(REACHED_END);
}

fn broken(home: &Path) {
    panic!("broken {}\nfor maxim", home.join("save.dat").display());
}

/// Panics while `tracing` formats it.
struct Unprintable<'a>(&'a Path);

impl fmt::Debug for Unprintable<'_> {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        broken(self.0);
        Ok(())
    }
}
