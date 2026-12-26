//! `savekeeper-cli backup` end to end (SPEC-01 §4.9, SPEC-10 T-10-14). The reports have only
//! files of a temporary folder: no system export runs and no UAC prompt is shown.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use assert_cmd::assert::Assert;
use assert_cmd::Command;
use predicates::prelude::*;
use predicates::str::contains;
use sk_core::config::ScanConfig;
use sk_core::env::Environment;
use sk_core::model::{
    Category, CollectorToggles, EnvironmentSnapshot, Finding, FindingId, LlmMode,
    ScanOptionsSnapshot, ScanReport, Sensitivity, Target, Totals,
};
use sk_core::template::PathTemplate;
use tempfile::TempDir;

/// `backup` takes the system-wide single-instance lock: one test at a time on this computer,
/// also when another checkout of the repository is tested. Closing the file or the end of the
/// process unlocks it; the empty file stays.
fn lock_backups() -> File {
    let path = std::env::temp_dir().join("savekeeper-backup-tests.lock");
    let mut options = File::options();
    let file = options.write(true).create(true).truncate(false).open(path);
    let file = file.unwrap();
    file.lock().unwrap();
    file
}

/// A copy of the CLI in its own folder, with a folder `to` for backups and the report
/// `r.json` with the folders `one` (selected by default) and `two`.
struct Cli {
    dir: TempDir,
    exe: PathBuf,
    ids: Vec<FindingId>,
    _lock: File,
}

impl Cli {
    fn new() -> Self {
        let lock = lock_backups();
        let dir = tempfile::tempdir().unwrap();
        let exe = format!("savekeeper-cli{}", std::env::consts::EXE_SUFFIX);
        let exe = dir.path().join(exe);
        fs::copy(env!("CARGO_BIN_EXE_savekeeper-cli"), &exe).unwrap();
        fs::create_dir(dir.path().join("to")).unwrap();
        let findings: Vec<Finding> = ["one", "two"]
            .map(|name| {
                let folder = dir.path().join("source").join(name);
                fs::create_dir_all(&folder).unwrap();
                fs::write(folder.join("save.dat"), format!("content of {name}")).unwrap();
                finding(name, &folder)
            })
            .into();
        let ids = findings.iter().map(|f| f.id.clone()).collect();
        let report = serde_json::to_string(&report(findings)).unwrap();
        fs::write(dir.path().join("r.json"), report).unwrap();
        Self {
            dir,
            exe,
            ids,
            _lock: lock,
        }
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.exe);
        cmd.args(["backup", "--report", "r.json", "--to", "to"])
            .args(args)
            .current_dir(self.dir.path())
            .env_remove("SK_LOG");
        cmd
    }

    fn config(&self, json: &str) {
        fs::write(self.dir.path().join("savekeeper.config.json"), json).unwrap();
    }

    /// Names in the target folder.
    fn written(&self) -> Vec<String> {
        fs::read_dir(self.dir.path().join("to"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    fn saved(&self, backup: &Path, finding: usize) -> PathBuf {
        let files = backup.join("files").join(self.ids[finding].as_str());
        files.join("save.dat")
    }

    /// No file next to the program, a log included, has `text`.
    fn assert_nowhere(&self, text: &str) {
        fn visit(dir: &Path, text: &[u8]) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    visit(&path, text);
                } else {
                    let content = fs::read(&path).unwrap();
                    let found = content.windows(text.len()).any(|part| part == text);
                    assert!(!found, "{}", path.display());
                }
            }
        }
        visit(self.dir.path(), text.as_bytes());
    }
}

fn finding(title: &str, folder: &Path) -> Finding {
    let target = Target::FileSet {
        root: PathTemplate::parse(&format!(r"{{DOCUMENTS}}\{title}")).unwrap(),
        resolved: folder.to_owned(),
        include: vec![],
        exclude: vec![],
    };
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::GameSave,
        app: None,
        title: title.to_owned(),
        evidence: vec![],
        stats: None,
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: title == "one",
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

fn report(findings: Vec<Finding>) -> ScanReport {
    let at = time::OffsetDateTime::UNIX_EPOCH;
    ScanReport {
        schema_version: ScanReport::SCHEMA_VERSION,
        scan_id: "11111111-2222-3333-4444-555555555555".parse().unwrap(),
        app_version: "1.0.0".to_owned(),
        started_at: at,
        finished_at: at,
        environment: EnvironmentSnapshot::from_env(&Environment::fake(Path::new("/fake"))),
        options: ScanOptionsSnapshot {
            roots: vec![],
            collectors: CollectorToggles::default(),
            llm: LlmMode::Off,
            max_depth: None,
            drives: None,
            exclude_digest: None,
        },
        findings,
        unknown_summaries: vec![],
        issues: vec![],
        totals: Totals::default(),
        owner: None,
    }
}

/// The path on standard output: only that is there.
fn output(assert: &Assert) -> PathBuf {
    let stdout = String::from_utf8(assert.get_output().stdout.clone()).unwrap();
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    PathBuf::from(stdout.trim_end())
}

#[test]
fn default_selection_in_a_zip() {
    let cli = Cli::new();
    let assert = cli.cmd(&[]).assert().code(0);
    let backup = output(&assert);
    assert!(backup.is_absolute());
    let name = backup.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("SaveKeeper-") && name.ends_with(".zip"));
    assert!(fs::read(&backup).unwrap().starts_with(b"PK"));
    assert_eq!(cli.written(), [name]);
    let source = cli.dir.path().join("source");
    let source = fs::read_to_string(source.join("one").join("save.dat")).unwrap();
    assert_eq!(source, "content of one");
}

#[test]
fn selection_in_a_folder() {
    let cli = Cli::new();
    let all = cli.cmd(&["--format", "dir", "--select", "all"]);
    let backup = output(&{ all }.assert().code(0));
    for (i, name) in ["one", "two"].into_iter().enumerate() {
        let saved = fs::read_to_string(cli.saved(&backup, i)).unwrap();
        assert_eq!(saved, format!("content of {name}"));
    }
    assert!(backup.join("logs").join("backup.log").is_file());
    let manifest = fs::read_to_string(backup.join("manifest.json")).unwrap();
    assert!(manifest.contains(env!("CARGO_PKG_VERSION")));

    // The format of the config, and a list of ids.
    cli.config(r#"{ "schema_version": 1, "backup": { "format": "dir" } }"#);
    let ids = format!("# only this\r\n{}\r\n", cli.ids[1].as_str());
    fs::write(cli.dir.path().join("ids.txt"), ids).unwrap();
    let backup = output(&cli.cmd(&["--select", "ids.txt"]).assert().code(0));
    assert!(!cli.saved(&backup, 0).exists());
    assert!(cli.saved(&backup, 1).is_file());
}

#[test]
fn encrypted_with_a_piped_passphrase() {
    let cli = Cli::new();
    // Also without `--encrypt`, if the config says so.
    cli.config(r#"{ "schema_version": 1, "backup": { "encrypt": true } }"#);
    let assert = cli
        .cmd(&[])
        .write_stdin("correct horse\r\n")
        .assert()
        .code(0)
        .stderr(contains("unencrypted copy").and(contains("correct horse").not()));
    let backup = output(&assert);
    assert_eq!(backup.extension().unwrap(), "age");
    let content = fs::read(&backup).unwrap();
    assert!(content.starts_with(b"age-encryption.org/v1\n-> scrypt "));
    assert!(cli.written().iter().all(|name| !name.contains(".partial")));
    cli.assert_nowhere("correct horse");
}

/// What Windows PowerShell 5 makes of a Russian passphrase.
#[test]
fn replaced_characters_are_a_warning() {
    let cli = Cli::new();
    cli.cmd(&["--encrypt"])
        .write_stdin("?????? 12\r\n")
        .assert()
        .code(0)
        .stderr(contains("PowerShell").and(contains("?????? 12").not()));
    let help = cli.cmd(&["--help"]).assert().code(0);
    help.stdout(contains("Windows PowerShell 5"));
}

/// `echo correct horse | ...` in cmd.
#[test]
fn a_space_at_the_end_is_a_warning() {
    let cli = Cli::new();
    cli.cmd(&["--encrypt"])
        .write_stdin("correct horse \r\n")
        .assert()
        .code(0)
        .stderr(contains("ends with a space").and(contains("correct horse").not()));
}

#[test]
fn bad_passphrase_writes_nothing() {
    let cli = Cli::new();
    for (input, message) in [("secret7\n", "at least 8 characters"), ("", "at least 8")] {
        cli.cmd(&["--encrypt"])
            .write_stdin(input)
            .assert()
            .code(1)
            .stdout("")
            .stderr(contains(message).and(contains("secret7").not()));
    }
    // This is refused before the passphrase is read.
    cli.cmd(&["--encrypt", "--format", "dir"])
        .write_stdin("secret7\n")
        .assert()
        .code(1)
        .stderr(contains("only a zip can be encrypted"));
    assert!(cli.written().is_empty());
    cli.assert_nowhere("secret7");
}

#[test]
fn a_missing_source_is_a_warning() {
    let cli = Cli::new();
    let one = cli.dir.path().join("source").join("one");
    fs::rename(&one, one.with_file_name("moved")).unwrap();
    let assert = cli.cmd(&["--select", "all"]).assert().code(3);
    let assert = assert.stderr(contains("not_found"));
    assert!(output(&assert).is_file());
}

/// The backup is made, and the exclusions, which may name the user, are not printed.
#[test]
fn changed_exclusions_are_a_warning() {
    let cli = Cli::new();
    let path = cli.dir.path().join("r.json");
    let mut report = ScanReport::from_json(&fs::read_to_string(&path).unwrap()).unwrap();
    report.options.exclude_digest = Some(ScanConfig::default().exclude_digest());
    fs::write(&path, serde_json::to_string(&report).unwrap()).unwrap();
    let message = "exclusions have changed since the scan";
    let assert = cli.cmd(&[]).assert().code(0);
    assert.stderr(contains(message).not());

    cli.config(r#"{ "schema_version": 1, "scan": { "exclude_globs": ["*maxim-secret*"] } }"#);
    let assert = cli.cmd(&["--format", "dir"]).assert().code(0);
    let assert = assert.stderr(
        contains(message)
            .and(contains("may be left out of the backup; scan again"))
            .and(contains("maxim-secret").not()),
    );
    assert!(cli.saved(&output(&assert), 0).is_file());
}

#[test]
fn errors_say_what_is_wrong() {
    let cli = Cli::new();
    fs::write(cli.dir.path().join("ids.txt"), "0123456789abcdef").unwrap();
    fs::write(cli.dir.path().join("bad.json"), "{}").unwrap();
    let inside = "source/one";
    for (args, message) in [
        (["--to", "missing"], "create it first"),
        (["--to", inside], "is inside the selected folder of \"one\""),
        (["--select", "ids.txt"], "0123456789abcdef"),
        (["--select", "missing.txt"], "cannot read the list"),
        (["--report", "missing.json"], "cannot read the report"),
        (["--report", "bad.json"], "not a scan report"),
    ] {
        let mut cmd = Command::new(&cli.exe);
        cmd.arg("backup").current_dir(cli.dir.path());
        for (name, value) in [("--report", "r.json"), ("--to", "to")] {
            if name != args[0] {
                cmd.args([name, value]);
            }
        }
        let assert = cmd.args(args).assert().code(1).stdout("");
        assert.stderr(contains(message));
    }
    assert!(cli.written().is_empty());
    let source = cli.dir.path().join("source").join("one");
    assert_eq!(fs::read_dir(source).unwrap().count(), 1);
}

/// SPEC-01 §5, T-01-08: a second instance running `backup` exits with 1.
#[cfg(windows)]
#[test]
fn backup_fails_while_another_instance_runs() {
    let cli = Cli::new();
    let first = sk_core::win::single_instance::acquire().unwrap();
    cli.cmd(&[])
        .assert()
        .code(1)
        .stderr(contains("another SaveKeeper instance is running"));
    assert!(cli.written().is_empty());
    drop(first);
    cli.cmd(&[]).assert().code(0);
}

/// Acceptance criterion (SPEC-10 §8): a locked file is reported with its process.
#[cfg(windows)]
#[test]
fn a_locked_file_is_a_warning() {
    use std::os::windows::fs::OpenOptionsExt;

    let cli = Cli::new();
    let held = cli.dir.path().join("source").join("one").join("held.db");
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true).share_mode(0);
    let _held = options.open(&held).unwrap();
    let pid = format!("{})", std::process::id());
    let assert = cli.cmd(&["--format", "dir"]).assert().code(3);
    let assert = assert.stderr(contains(r"{DOCUMENTS}\one\held.db").and(contains(pid)));
    assert!(cli.saved(&output(&assert), 0).is_file());
}
