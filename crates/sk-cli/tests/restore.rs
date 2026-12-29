//! `savekeeper-cli restore` end to end (SPEC-01 §4.9, SPEC-13 T-13-08). The backups are
//! synthetic: everything they restore is in the temporary folder of the test, given as
//! `{DRIVE:X}\...`. No test asks for a step with something that winget, `netsh` or `pnputil`
//! would do, and none replaces a file: the old ones are kept at the root of the drive.

#![cfg(windows)]
// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

#[path = "../src/restore/tests/saved.rs"]
mod saved;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use assert_cmd::assert::Assert;
use assert_cmd::Command;
use predicates::prelude::*;
use predicates::str::contains;
use saved::{snapshot, Saved};
use serde_json::json;
use sk_core::env::Environment;
use sk_core::model::{FindingId, RegHive};
use sk_core::registry::{RegistryReader, SystemRegistry};
use sk_testkit::RegTestKey;
use tempfile::TempDir;

const ONE: &str = "3fa2c9e01b7d44aa";
const TWO: &str = "91bd0f7e2c3a1188";

/// `backup` and `restore` take the system-wide single-instance lock; the same file as in the
/// tests of `backup`.
fn lock() -> File {
    let path = std::env::temp_dir().join("savekeeper-backup-tests.lock");
    let mut options = File::options();
    let file = options.write(true).create(true).truncate(false).open(path);
    let file = file.unwrap();
    file.lock().unwrap();
    file
}

/// A copy of the CLI in its own folder `app`.
struct Cli {
    dir: TempDir,
    exe: PathBuf,
    _lock: File,
}

impl Cli {
    fn new() -> Self {
        let lock = lock();
        let dir = saved::temp();
        let app = dir.path().join("app");
        fs::create_dir(&app).unwrap();
        let exe = app.join("savekeeper-cli.exe");
        fs::copy(env!("CARGO_BIN_EXE_savekeeper-cli"), &exe).unwrap();
        Self {
            dir,
            exe,
            _lock: lock,
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.exe);
        cmd.args(args)
            .current_dir(self.dir.path())
            .env_remove("SK_LOG")
            .timeout(Duration::from_secs(300));
        cmd
    }

    fn restore(&self, from: &Path, args: &[&str]) -> Command {
        let mut cmd = self.command(&["restore", "--from"]);
        cmd.arg(from).args(args);
        cmd
    }

    /// The folder that the backups restore.
    fn game(&self) -> PathBuf {
        self.dir.path().join("Игра")
    }

    fn template(&self) -> String {
        let path = self.game().to_str().unwrap().to_owned();
        let (letter, rest) = path.split_once(':').unwrap();
        format!("{{DRIVE:{letter}}}{rest}")
    }

    fn saved(&self) -> Saved {
        let env = Environment::detect().unwrap();
        Saved::new(self.dir.path().join("saved"), &env)
    }

    /// A backup folder with `a.txt` and `b.txt`, and `hosts`, which nobody restores.
    fn game_backup(&self) -> PathBuf {
        let mut saved = self.saved();
        let files = [("a.txt", "saved a"), ("b.txt", "saved b")];
        saved.files(ONE, "Game", &self.template(), &files);
        saved.export(TWO, "hosts", "complete", &[("hosts", "127.0.0.1")]);
        saved.finish()
    }

    /// Makes a backup of the folder with the CLI and moves the folder away.
    fn back_up(&self, args: &[&str], stdin: &str) -> PathBuf {
        fs::create_dir(self.game()).unwrap();
        fs::write(self.game().join("a.txt"), "saved a").unwrap();
        let target = json!({
            "kind": "file_set", "root": self.template(), "resolved": self.game(),
            "include": [], "exclude": []
        });
        let id = FindingId::for_target(&serde_json::from_value(target.clone()).unwrap());
        let env = Environment::detect().unwrap();
        let report = json!({
            "schema_version": sk_core::model::ScanReport::SCHEMA_VERSION,
            "scan_id": "11111111-2222-3333-4444-555555555555", "app_version": "1.0.0",
            "started_at": "2026-09-28T14:30:00Z", "finished_at": "2026-09-28T14:30:00Z",
            "environment": sk_core::model::EnvironmentSnapshot::from_env(&env),
            "options": { "roots": [], "collectors": sk_core::model::CollectorToggles::default(),
                "llm": "off", "max_depth": null, "drives": null },
            "findings": [{
                "id": id, "target": target, "category": "game_save", "app": null,
                "title": "Game", "evidence": [], "stats": null, "sensitivity": "none",
                "score": null, "default_selected": true, "requires_elevation": false,
                "tags": [], "children": [], "notes_key": null
            }],
            "unknown_summaries": [], "issues": [],
            "totals": sk_core::model::Totals::default(),
        });
        let path = self.dir.path().join("r.json");
        fs::write(&path, report.to_string()).unwrap();
        fs::create_dir(self.dir.path().join("to")).unwrap();
        let mut cmd = self.command(&["backup", "--report", "r.json", "--to", "to"]);
        let assert = cmd.args(args).write_stdin(stdin).assert().code(0);
        fs::rename(self.game(), self.dir.path().join("moved")).unwrap();
        output(&assert)
    }

    fn restores(&self) -> PathBuf {
        let app = self.exe.parent().unwrap();
        app.join("savekeeper-data").join("restores")
    }
}

/// The path on standard output: only that is there.
fn output(assert: &Assert) -> PathBuf {
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    PathBuf::from(stdout.trim_end())
}

#[test]
fn a_backup_of_the_cli_comes_back() {
    let cli = Cli::new();
    let backup = cli.back_up(&[], "");
    let content = fs::read(&backup).unwrap();
    let assert = cli.restore(&backup, &[]).assert().code(0);
    let report = output(&assert);
    assert_eq!(report.parent().unwrap(), cli.restores());
    let json = fs::read_to_string(&report).unwrap();
    assert!(json.contains("\"finished\""), "{json}");
    assert!(report.with_extension("jsonl").is_file());
    assert.stderr(contains("Files: done").and(contains("Undo: possible")));

    let restored = cli.game().join("a.txt");
    let moved = cli.dir.path().join("moved").join("a.txt");
    assert_eq!(fs::read(&restored).unwrap(), b"saved a");
    let time = |path: &Path| fs::metadata(path).unwrap().modified().unwrap();
    assert_eq!(time(&restored), time(&moved));
    // P1: the backup is only read.
    assert_eq!(fs::read(&backup).unwrap(), content);
}

#[test]
fn a_dry_run_creates_nothing() {
    let cli = Cli::new();
    let backup = cli.game_backup();
    fs::create_dir(cli.game()).unwrap();
    fs::write(cli.game().join("a.txt"), "mine").unwrap();
    let before = snapshot(cli.dir.path());
    let steps = "files,registry,wifi,programs,drivers";
    for args in [
        &["--dry-run"][..],
        &["--dry-run", "--verify", "--strategy", "overwrite"],
        &["--dry-run", "--steps", steps],
    ] {
        let assert = cli.restore(&backup, args).assert().code(0);
        assert
            .stdout(
                contains("This was a dry run")
                    .and(contains("hosts (system/hosts)"))
                    .and(contains(format!("\"Game\" -> {}", cli.game().display()))),
            )
            .stderr("");
        assert!(snapshot(cli.dir.path()) == before, "{args:?}");
    }
}

#[test]
fn existing_files_stay_or_get_a_neighbour() {
    let cli = Cli::new();
    let backup = cli.game_backup();
    fs::create_dir(cli.game()).unwrap();
    let mine = cli.game().join("a.txt");
    fs::write(&mine, "mine").unwrap();
    let assert = cli.restore(&backup, &[]).assert().code(0);
    assert.stderr(contains("NOT written"));
    assert_eq!(fs::read(&mine).unwrap(), b"mine");
    assert_eq!(fs::read(cli.game().join("b.txt")).unwrap(), b"saved b");

    let args = ["--strategy", "rename"];
    cli.restore(&backup, &args).assert().code(0);
    assert_eq!(fs::read(&mine).unwrap(), b"mine");
    let renamed = cli.game().join("a (restored).txt");
    assert_eq!(fs::read(renamed).unwrap(), b"saved a");
}

#[test]
fn an_encrypted_backup_needs_its_passphrase() {
    let cli = Cli::new();
    let backup = cli.back_up(&["--encrypt"], "correct horse\n");
    for (stdin, message) in [
        ("wrong horse\n", "the passphrase does not open the backup"),
        ("\n", "no passphrase was given"),
    ] {
        let assert = cli.restore(&backup, &[]).write_stdin(stdin).assert();
        let assert = assert.code(1).stdout("");
        assert.stderr(contains(message).and(contains("horse").not()));
    }
    assert!(!cli.game().exists() && !cli.restores().exists());
    let mut cmd = cli.restore(&backup, &["--dry-run"]);
    let assert = cmd.write_stdin("correct horse\r\n").assert().code(0);
    assert.stdout(contains("Game").and(contains("horse").not()));
    let mut cmd = cli.restore(&backup, &[]);
    let assert = cmd.write_stdin("correct horse\n").assert().code(0);
    assert.stderr(contains("horse").not());
    assert_eq!(fs::read(cli.game().join("a.txt")).unwrap(), b"saved a");
}

#[test]
fn a_bad_backup_is_an_error() {
    let cli = Cli::new();
    let zip = cli.back_up(&[], "");
    let content = fs::read(&zip).unwrap();
    let cut = cli.dir.path().join("cut.zip");
    fs::write(&cut, &content[..content.len() / 2]).unwrap();
    let text = cli.dir.path().join("text.zip");
    fs::write(&text, "text").unwrap();
    let unsafe_backup = cli.game_backup();
    let manifest = unsafe_backup.join("manifest.json");
    let forged = fs::read_to_string(&manifest).unwrap();
    let forged = forged.replace("/a.txt", "/../../../a\\u001b.txt");
    fs::write(&manifest, forged).unwrap();
    for (path, message) in [
        (cut, "error: "),
        (text, "is not a backup of SaveKeeper"),
        (cli.dir.path().join("missing.zip"), "cannot read the backup"),
        (unsafe_backup, "not safe to restore"),
    ] {
        let assert = cli.restore(&path, &[]).assert().code(1).stdout("");
        assert.stderr(contains(message).and(contains("\u{1b}").not()));
    }
    assert!(!cli.game().exists() && !cli.restores().exists());
}

#[test]
fn a_damaged_file_is_a_warning() {
    let cli = Cli::new();
    let backup = cli.game_backup();
    let damaged = backup.join("files").join(ONE).join("a.txt");
    fs::write(damaged, "Saved a").unwrap();
    let assert = cli.restore(&backup, &["--dry-run", "--verify"]).assert();
    let assert = assert.code(3);
    assert.stdout(contains("a.txt: it is damaged in the backup"));
    let assert = cli.restore(&backup, &[]).assert().code(3);
    assert.stderr(contains("damaged in the backup"));
    assert!(!cli.game().join("a.txt").exists());
    assert!(cli.game().join("b.txt").is_file());
}

/// No step restores `hosts`, but the user asked for a check: the exit code says that it failed.
#[test]
fn verify_fails_for_a_damaged_file_for_the_user() {
    let cli = Cli::new();
    let backup = cli.game_backup();
    let exports = backup.join("system").join("hosts");
    let file = fs::read_dir(exports).unwrap().next().unwrap().unwrap();
    fs::write(file.path(), "damaged").unwrap();
    let message = "hosts (system/hosts): files are damaged or missing";
    let assert = cli.restore(&backup, &["--dry-run", "--verify"]).assert();
    assert.code(3).stdout(contains(message));
    let assert = cli.restore(&backup, &["--verify"]).assert().code(3);
    assert.stderr(contains(message));
    assert_eq!(fs::read(cli.game().join("a.txt")).unwrap(), b"saved a");
    // Without `--verify` nobody has looked.
    cli.restore(&backup, &["--dry-run"]).assert().code(0);
}

/// FR-13-10: nobody can answer the question, so nothing at all is done.
#[test]
fn programs_need_a_console() {
    let cli = Cli::new();
    let backup = cli.game_backup();
    let steps = ["--steps", "programs,files"];
    let assert = cli.restore(&backup, &steps).write_stdin("yes\n").assert();
    assert
        .code(1)
        .stderr(contains("run it in a console window"));
    assert!(!cli.game().exists() && !cli.restores().exists());
}

#[test]
fn a_restore_waits_for_no_other_instance() {
    let cli = Cli::new();
    let backup = cli.game_backup();
    let first = sk_core::win::single_instance::acquire().unwrap();
    let assert = cli.restore(&backup, &[]).assert().code(1);
    assert.stderr(contains("another SaveKeeper instance is running"));
    assert!(!cli.game().exists());
    // It changes nothing.
    cli.restore(&backup, &["--dry-run"]).assert().code(0);
    drop(first);
    cli.restore(&backup, &[]).assert().code(0);
}

/// `restore ... | head`: the reader is gone before the first line. The restore goes on, and the
/// exit code tells how it ended.
#[test]
fn closed_output_does_not_stop_the_restore() {
    let cli = Cli::new();
    let backup = cli.game_backup();
    for (args, is_restored) in [(&["--dry-run"][..], false), (&[], true)] {
        let mut cmd = std::process::Command::new(&cli.exe);
        cmd.args(["restore", "--from"])
            .arg(&backup)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        drop((child.stdout.take(), child.stderr.take()));
        assert_eq!(child.wait().unwrap().code(), Some(0), "{args:?}");
        assert_eq!(cli.game().join("b.txt").is_file(), is_restored);
    }
    // An error keeps its code too.
    let mut cmd = std::process::Command::new(&cli.exe);
    cmd.args(["restore", "--from", "no-such-backup.zip"])
        .current_dir(cli.dir.path())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    drop(child.stderr.take());
    assert_eq!(child.wait().unwrap().code(), Some(1));
}

/// With the real `reg.exe`, in a key of the test. Only if the step is named.
#[test]
fn registry_values_come_back() {
    let cli = Cli::new();
    let key = RegTestKey::new();
    let mut saved = cli.saved();
    let text = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\{}]\r\n\"a\"=\"saved\"\r\n\r\n",
        key.subkey()
    );
    let mut content = vec![0xff, 0xfe];
    content.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    let target = json!({
        "kind": "registry", "hive": "hkcu", "key": key.subkey(), "recursive": true
    });
    saved.finding(TWO, "Key", target);
    let path = format!("registry/{TWO}.reg");
    fs::create_dir(saved.path.join("registry")).unwrap();
    fs::write(saved.path.join(&path), &content).unwrap();
    let finding = &mut saved.manifest["findings"][0];
    finding["archive_path"] = path.into();
    finding["size"] = content.len().into();
    finding["blake3"] = saved::hash(&content).into();
    let backup = saved.finish();

    let value = || SystemRegistry.string_value(RegHive::Hkcu, key.subkey(), "a");
    let assert = cli.restore(&backup, &[]).assert().code(0);
    assert.stderr(contains("--steps does not name it: registry"));
    let steps = ["--steps", "registry", "--dry-run"];
    let assert = cli.restore(&backup, &steps).assert().code(0);
    assert.stdout(contains(format!("HKCU\\{}", key.subkey())));
    assert_eq!(value(), None);
    let assert = cli.restore(&backup, &steps[..2]).assert().code(0);
    assert.stderr(contains("1 keys restored"));
    assert_eq!(value().as_deref(), Some("saved"));
}
