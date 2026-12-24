//! Tests of `find_lockers` (SPEC-10 T-10-06, §6).

#![allow(clippy::unwrap_used)]

use super::*;

fn process(pid: u32) -> RmProcess {
    RmProcess {
        pid,
        name: "chrome.exe".to_owned(),
        app_name: "Google Chrome".to_owned(),
        app_type: RmAppType::MainWindow,
    }
}

fn paths(count: usize) -> Vec<PathBuf> {
    (0..count)
        .map(|i| PathBuf::from(format!("file{i}")))
        .collect()
}

#[test]
fn free_batches_take_one_query_each() {
    let paths = paths(BATCH + 1);
    let mut sizes = Vec::new();
    let found = find_with(&paths, |batch| {
        sizes.push(batch.len());
        Ok(Vec::new())
    })
    .unwrap();
    assert_eq!(sizes, [BATCH, 1]);
    assert!(found.iter().all(|(_, processes)| processes.is_empty()));
    assert!(found.iter().map(|(path, _)| path).eq(&paths));
}

#[test]
fn held_batch_is_queried_path_by_path() {
    let paths = paths(3);
    let held = paths[1].clone();
    let mut sizes = Vec::new();
    let found = find_with(&paths, |batch| {
        sizes.push(batch.len());
        Ok(if batch.contains(&held) {
            vec![process(7)]
        } else {
            Vec::new()
        })
    })
    .unwrap();
    assert_eq!(sizes, [3, 1, 1, 1]);
    assert_eq!(
        found,
        [
            (paths[0].clone(), Vec::new()),
            (held.clone(), vec![LockingProcess::from(process(7))]),
            (paths[2].clone(), Vec::new()),
        ]
    );
}

#[test]
fn query_error_is_returned() {
    let result = find_with(&paths(1), |_| Err(io::Error::other("no session")));
    let error = RmError::from(result.unwrap_err());
    assert!(error.to_string().contains("no session"));
}

#[test]
fn no_paths_give_an_empty_result() {
    assert_eq!(find_lockers(&[]).unwrap(), []);
}

#[cfg(windows)]
mod win {
    use std::fs;
    use std::io::{BufRead, BufReader};
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    use super::*;

    /// A child process that holds a file with no sharing; stopped on drop.
    struct Holder(Child);

    impl Holder {
        /// Starts the child and waits until it has opened `path`.
        fn start(path: &Path) -> Self {
            let powershell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
            let script = "$ErrorActionPreference = 'Stop'; \
                $f = [IO.File]::Open($env:SK_TEST_HOLD, 'Open', 'Read', 'None'); \
                [Console]::Out.WriteLine('ready'); \
                [void][Console]::In.ReadLine()";
            let child = Command::new(powershell)
                .args(["-NoProfile", "-NonInteractive", "-Command", script])
                .env("SK_TEST_HOLD", path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut holder = Self(child);
            let mut line = String::new();
            BufReader::new(holder.0.stdout.take().unwrap())
                .read_line(&mut line)
                .unwrap();
            assert_eq!(line.trim(), "ready");
            holder
        }
    }

    impl Drop for Holder {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn file_held_by_a_child_process_yields_its_pid() {
        let base =
            std::path::absolute(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp"))
                .unwrap();
        fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("sk-backup-lockers-")
            .tempdir_in(&base)
            .unwrap();
        let free = dir.path().join("free.sav");
        let held = dir.path().join("held.sav");
        fs::write(&free, b"save").unwrap();
        fs::write(&held, b"save").unwrap();
        let files = [free.clone(), held.clone()];

        let holder = Holder::start(&held);
        let sharing_violation = fs::File::open(&held).unwrap_err();
        assert_eq!(sharing_violation.raw_os_error(), Some(32));

        let found = find_lockers(&files).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0], (free, Vec::new()));
        assert_eq!(found[1].0, held);
        let processes = &found[1].1;
        assert_eq!(processes.len(), 1, "{processes:?}");
        assert_eq!(processes[0].pid, holder.0.id());
        assert!(processes[0].name.eq_ignore_ascii_case("powershell.exe"));
        assert!(!processes[0].app_name.is_empty());

        drop(holder);
        let found = find_lockers(&files).unwrap();
        assert!(found.iter().all(|(_, processes)| processes.is_empty()));
    }
}
