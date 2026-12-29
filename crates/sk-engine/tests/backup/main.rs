//! `BackupJob` with the real scanner and exclusions (SPEC-10 T-10-14, §6, §8). No program is
//! started and no UAC prompt is shown: the elevation broker is a mock.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

mod exclusions;
mod exports;
mod pc;
mod phases;
mod restore;
#[cfg(windows)]
mod win;

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sk_backup::{
    BackupError, BackupResult, BackupStatus, ErrorCode, EstimateWarning, ExportStatus,
    FindingStatus, Passphrase,
};
use sk_core::config::BackupFormat;
use sk_core::events::{BackupPhase, Event};
use sk_core::fs::{Exclusion, PathFilter};
use sk_core::model::{CollectorToggles, Finding, FindingId, ScanReport, Target};
use sk_core::registry::MemRegistry;
use sk_core::win::elevation::{ElevationError, MockBroker};
use sk_core::CancellationToken;
use sk_engine::{BackupJob, ScanOptions, ScanPipeline};
use sk_scan::ExcludeSet;
use sk_system::SystemCollector;
use tokio::sync::mpsc::unbounded_channel;

use exports::FakeExports;
use pc::*;
use phases::phases;

type RunResult = Result<BackupResult, BackupError>;

fn ids(findings: &[Finding]) -> BTreeSet<FindingId> {
    findings.iter().map(|f| f.id.clone()).collect()
}

/// Runs `job` for all `findings`; returns its events too.
async fn run(
    pc: &Pc,
    job: &BackupJob,
    findings: &[Finding],
    cancel: CancellationToken,
) -> (RunResult, Vec<Event>) {
    let (tx, mut rx) = unbounded_channel();
    let report = pc.report(findings);
    let result = job
        .run(report, ids(findings), pc.backup_target(), tx, cancel)
        .await;
    let mut events = Vec::new();
    while let Ok(event) = rx.try_recv() {
        events.push(event);
    }
    (result, events)
}

/// Acceptance criteria (§8): everything of a fixture is saved byte for byte, the backup is
/// verified, and no source file is changed.
#[tokio::test]
async fn full_cycle_of_a_fixture() {
    let mut pc = Pc::fixture("gamer");
    // The folder of all programs is excluded, but this one is selected explicitly.
    pc.write(
        r"{APPDATA}\discord\modules\node_modules\a.js",
        b"excluded by name",
    );
    let steam = pc.path(r"{STEAM}\userdata");
    let name = steam.file_name().unwrap();
    assert_eq!(
        ExcludeSet::builtin(&pc.env).check(&steam, name, true),
        Exclusion::Exclude
    );
    let files = [
        pc.set(r"{STEAM}\userdata"),
        pc.set(r"{LOCALLOW}\Team Cherry\Hollow Knight"),
        pc.set(r"{LOCALAPPDATA}\FactoryGame\Saved\SaveGames"),
        pc.set(r"{DOCUMENTS}\My Games"),
        pc.set(r"{SAVED_GAMES}\CD Projekt Red"),
        pc.set_without(r"{APPDATA}\discord", &["Cache/**", "Code Cache/**"]),
        pc.file(r"{APPDATA}\obs-studio\global.ini"),
        pc.file(r"{DESKTOP}\desktop.ini"),
    ];
    let mut findings = files.to_vec();
    findings.push(registry_finding());
    if cfg!(windows) {
        // The real exporters, but only those that start no program.
        findings.extend([export("programs"), export("checklist")]);
    }
    let before = snapshot(&pc.root());

    for format in FORMATS {
        pc.config.backup.format = format;
        let started = Instant::now();
        let (result, events) = run(&pc, &pc.job(), &findings, CancellationToken::new()).await;
        let elapsed = started.elapsed();
        let result = result.unwrap();
        assert_eq!(result.status, BackupStatus::Complete, "{:?}", result);

        let saved = contents(&result.output_path);
        let all: Vec<&Finding> = files.iter().collect();
        assert_saved(&saved, &all, &["Cache/", "node_modules/"]);
        let manifest = manifest(&saved);
        assert!(manifest.verification.performed && manifest.verification.ok);
        assert!(manifest.verification.mismatches.is_empty());
        assert_eq!(manifest.verification.checked_files, manifest.totals.files);
        assert_eq!(manifest.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(manifest.findings.len(), findings.len());
        for finding in &manifest.findings {
            assert_eq!(finding.status, FindingStatus::Complete, "{finding:?}");
        }
        if cfg!(windows) {
            assert!(saved.contains_key("system/programs/programs.csv"));
            assert!(saved.contains_key("system/checklist/checklist.md"));
        }

        for name in ["report.html", "README.txt", "logs/backup.log"] {
            assert!(!saved[name].is_empty(), "{name}");
        }
        let log = text(&saved, "logs/backup.log");
        assert!(log.contains(&manifest.backup_id.to_string()), "{log}");
        assert!(!log.contains("Users"), "a path of this machine: {log}");

        // Only the backup is left, and no source is changed.
        let name = result.output_path.file_name().unwrap().to_str().unwrap();
        assert!(pc.in_target().iter().any(|n| n == name));
        assert!(pc.in_target().iter().all(|n| !n.contains(".partial")));
        assert!(!pc.data().exists());
        assert!(snapshot(&pc.root()) == before, "the sources are changed");

        assert_throttled(&events, elapsed);
        let mut expected = vec![
            BackupPhase::Registry,
            BackupPhase::Files,
            BackupPhase::Verify,
            BackupPhase::Finish,
        ];
        if cfg!(windows) {
            expected.insert(0, BackupPhase::Exports);
        }
        assert_eq!(phases(&events), expected);
    }
    assert_eq!(pc.in_target(), ["backup", "backup.zip"]);
}

/// At most ten `BackupProgress` a second in a phase, and the last one is not lost (FR-10-13).
fn assert_throttled(events: &[Event], elapsed: Duration) {
    let progress: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::BackupProgress {
                bytes_done,
                bytes_total,
                files_done,
                files_total,
                current,
            } => {
                assert!(!current.as_ref().unwrap().contains("Users"));
                Some((bytes_done == bytes_total, files_done == files_total))
            }
            _ => None,
        })
        .collect();
    // A phase starts with a progress, and the last one before it is not held back.
    let limit = elapsed.as_millis() / 100 + 2 + 2 * phases(events).len() as u128;
    assert!(progress.len() as u128 <= limit, "{} events", progress.len());
    assert_eq!(progress.last(), Some(&(true, true)));
}

/// A scan, its default selection and a backup of that.
#[tokio::test]
async fn scan_and_backup_of_a_fixture() {
    let mut pc = Pc::fixture("developer");
    pc.env.user_sid = Some("S-1-5-21-1-2-3-1001".to_owned());
    let before = snapshot(&pc.root());
    let pipeline = ScanPipeline::new(Arc::new(pc.config.clone()))
        .with_environment(pc.env.clone())
        .with_rules_registry(Arc::new(MemRegistry::new()))
        .with_games_registry(Arc::new(MemRegistry::new()))
        .with_system_registry(Arc::new(MemRegistry::new()))
        .with_collector(Arc::new(SystemCollector::with_exporters(Vec::new())));
    let (tx, _rx) = unbounded_channel();
    // Without the games: their manifest would be downloaded.
    let options = ScanOptions {
        collectors: CollectorToggles {
            games: false,
            ..CollectorToggles::default()
        },
        ..ScanOptions::default()
    };
    let report = pipeline
        .run(options, tx.clone(), CancellationToken::new())
        .await
        .unwrap();
    let selection: BTreeSet<FindingId> = report
        .findings
        .iter()
        // `git bundle` would start git.
        .filter(|f| f.default_selected && !f.tags.iter().any(|t| t == "git-bundle"))
        .filter(|f| !matches!(f.target, Target::SystemExport { .. }))
        .map(|f| f.id.clone())
        .collect();
    assert!(selection.len() > 3, "{selection:?}");
    assert_only_files_of(&pc, &report, &selection);
    let tag = report.owner.clone().unwrap();
    assert_eq!(Some(&tag), pc.env.owner_tag().as_ref());

    let result = pc
        .job()
        .run(
            Arc::new(report),
            selection.clone(),
            pc.backup_target(),
            tx,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let saved = contents(&result.output_path);
    let manifest = manifest(&saved);
    assert!(manifest.verification.ok);
    assert_eq!(manifest.findings.len(), selection.len());
    assert!(manifest.entries.len() > 5);
    // Whose scan it was stays in the report (SPEC-02 §6).
    for (name, content) in &saved {
        let text = String::from_utf8_lossy(content);
        assert!(
            !text.contains(&tag) && !text.contains("S-1-5-21-1-2-3"),
            "{name}"
        );
    }
    // Every entry leads back to a file with the same content.
    for entry in manifest.entries.iter().filter(|e| e.blake3.is_some()) {
        let source = entry.source.resolve(&pc.env, &Default::default()).remove(0);
        let content = &saved[&entry.archive_path];
        assert!(fs::read(&source).unwrap() == *content, "{source:?}");
    }
    assert!(snapshot(&pc.root()) == before, "the sources are changed");
}

/// The backup must never read the files of the machine that runs the test.
fn assert_only_files_of(pc: &Pc, report: &ScanReport, selection: &BTreeSet<FindingId>) {
    for finding in &report.findings {
        let (Target::FileSet { resolved, .. } | Target::File { resolved, .. }) = &finding.target
        else {
            assert!(!selection.contains(&finding.id), "{finding:?}");
            continue;
        };
        assert!(resolved.starts_with(pc.root()), "{}", resolved.display());
    }
}

#[tokio::test]
async fn encrypted_backup_opens_with_the_passphrase_only() {
    const PASSPHRASE: &str = "пароль №1 hunter2";
    let pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let findings = [pc.set(r"{APPDATA}\App")];
    let job = pc.job().with_passphrase(Passphrase::from(PASSPHRASE));
    let (result, events) = run(&pc, &job, &findings, CancellationToken::new()).await;
    let result = result.unwrap();
    assert_eq!(result.unencrypted_copy, None);
    assert_eq!(pc.in_target(), ["backup.README.txt", "backup.zip.age"]);

    let encrypted = fs::read(&result.output_path).unwrap();
    let open = |passphrase: &str| {
        let identity = age::scrypt::Identity::new(Passphrase::from(passphrase));
        let mut plain = Vec::new();
        age::Decryptor::new(&encrypted[..])
            .and_then(|d| d.decrypt(std::iter::once(&identity as _)))
            .ok()?
            .read_to_end(&mut plain)
            .ok()?;
        Some(plain)
    };
    assert!(open("another passphrase").is_none());
    let saved = unzip(std::io::Cursor::new(open(PASSPHRASE).unwrap()));
    assert_saved(&saved, &[&findings[0]], &[]);
    assert!(manifest(&saved).container.encrypted);
    // It is nowhere else, not even in the encrypted part.
    for content in saved.values() {
        assert!(!String::from_utf8_lossy(content).contains(PASSPHRASE));
    }
    let shown = format!("{events:?} {result:?}");
    assert!(!shown.contains("hunter2"));
}

/// `config.backup.encrypt` never ends in a plain backup.
#[tokio::test]
async fn encryption_without_a_passphrase_writes_nothing() {
    let mut pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    pc.config.backup.encrypt = true;
    let findings = [pc.set(r"{APPDATA}\App")];
    let (result, _) = run(&pc, &pc.job(), &findings, CancellationToken::new()).await;
    let error = result.unwrap_err();
    assert!(matches!(
        error,
        BackupError::PassphraseTooShort { min_chars: 8 }
    ));

    let job = pc
        .job()
        .with_format(BackupFormat::Dir)
        .with_passphrase(Passphrase::from("long enough"));
    let (result, _) = run(&pc, &job, &findings, CancellationToken::new()).await;
    assert!(matches!(result, Err(BackupError::Blocked { .. })));
    assert!(pc.in_target().is_empty());
}

#[test]
fn request_has_the_options_of_the_config() {
    let mut pc = Pc::new();
    pc.config.backup.format = BackupFormat::Dir;
    pc.config.backup.compression_level = 200;
    pc.config.backup.verify = false;
    let request = |job: &BackupJob| {
        job.request(pc.report(&[]), BTreeSet::new(), pc.backup_target())
            .options
    };
    let options = request(&pc.job());
    assert_eq!(options.format, BackupFormat::Dir);
    assert_eq!(options.compression_level, 9);
    assert!(!options.verify && !options.keep_partial_on_cancel);
    assert!(options.encryption.is_none());
    let options = request(&pc.job().with_format(BackupFormat::Zip));
    assert_eq!(options.format, BackupFormat::Zip);
}

#[tokio::test]
async fn warnings_and_declined_rights_do_not_stop_the_backup() {
    let pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let findings = [pc.set(r"{APPDATA}\App"), export("warns"), export("drivers")];
    let broker = Arc::new(MockBroker::new().with_result(Err(ElevationError::Denied)));
    let job = pc
        .job()
        .with_elevation(broker.clone())
        .with_exporters(Arc::new(FakeExports {
            started: Box::new(|| ()),
        }));
    let (result, events) = run(&pc, &job, &findings, CancellationToken::new()).await;
    let result = result.unwrap();
    assert_eq!(broker.tasks().len(), 1);
    assert_eq!(result.status, BackupStatus::CompleteWithIssues);
    let saved = contents(&result.output_path);
    assert_saved(&saved, &[&findings[0]], &[]);
    assert_eq!(text(&saved, "system/warns/a.txt"), "exported");
    let manifest = manifest(&saved);
    let denied = manifest.exports.iter().find(|e| e.exporter_id == "drivers");
    assert_eq!(denied.unwrap().status, ExportStatus::ElevationDenied);
    assert_eq!(manifest.errors[0].code, ErrorCode::ElevationDenied);

    // The warning is not in the manifest, but in the events, the report and the log.
    let issues: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Issue { issue } => Some(issue.message_key.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(issues, ["issue.system.test"]);
    let log = text(&saved, "logs/backup.log");
    assert!(log.contains("issue.system.test name=HomeNet"), "{log}");
    assert!(log.contains("drivers elevation_denied"), "{log}");
}

/// Acceptance criterion (§8): the cancellation stops the backup, nothing is left.
#[tokio::test]
async fn cancelled_backup_leaves_nothing() {
    let pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let findings = [pc.set(r"{APPDATA}\App"), export("slow"), export("warns")];
    let before = snapshot(&pc.root());
    for format in FORMATS {
        let cancel = CancellationToken::new();
        let at = Arc::new(Mutex::new(Vec::new()));
        let (token, time) = (cancel.clone(), Arc::clone(&at));
        let job = pc
            .job()
            .with_format(format)
            .with_exporters(Arc::new(FakeExports {
                started: Box::new(move || {
                    time.lock().unwrap().push(Instant::now());
                    token.cancel();
                }),
            }));
        let (result, _) = run(&pc, &job, &findings, cancel).await;
        assert!(result.unwrap_err().is_cancelled());
        let exports = at.lock().unwrap().clone();
        assert_eq!(exports.len(), 1, "nothing starts after the cancellation");
        // It takes far less than the second of the criterion, but not on a busy machine.
        assert!(exports[0].elapsed() < Duration::from_secs(10));
        assert!(pc.in_target().is_empty(), "{:?}", pc.in_target());
        assert!(!pc.data().exists());
    }
    assert!(snapshot(&pc.root()) == before);
}

/// The window is closed while the backup runs.
#[tokio::test]
async fn dropped_run_cancels_the_backup() {
    let pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let findings = [pc.set(r"{APPDATA}\App"), export("slow")];
    let started = Arc::new(tokio::sync::Notify::new());
    let notify = Arc::clone(&started);
    let job = pc.job().with_exporters(Arc::new(FakeExports {
        started: Box::new(move || notify.notify_one()),
    }));
    tokio::select! {
        _ = run(&pc, &job, &findings, CancellationToken::new()) => panic!("it waits for ever"),
        () = started.notified() => {}
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while !pc.in_target().is_empty() {
        assert!(Instant::now() < deadline, "{:?}", pc.in_target());
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// What a crashed backup left in the data folder may hold Wi-Fi keys: the user is told, but
/// it is not removed.
#[tokio::test]
async fn leftovers_in_the_data_folder_are_reported() {
    let pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let findings = [pc.set(r"{APPDATA}\App")];
    let left = pc.data().join("backup.tmp-2.partial");
    let key = left.join("exports").join("wifi").join("Wi-Fi.xml");
    fs::create_dir_all(key.parent().unwrap()).unwrap();
    fs::create_dir(pc.data().join("backup.tmp.partial")).unwrap();
    fs::write(&key, "key").unwrap();
    let job = pc.job();
    let request = job.request(pc.report(&findings), ids(&findings), pc.backup_target());
    let estimate = job.estimate(&request).unwrap();
    assert!(estimate.blockers.is_empty());
    let stale: Vec<_> = estimate
        .warnings
        .into_iter()
        .filter(|w| matches!(w, EstimateWarning::StalePartial { .. }))
        .collect();
    // An empty folder has nothing to warn about.
    let [EstimateWarning::StalePartial {
        path,
        modified: Some(_),
        bytes: None,
    }] = stale.as_slice()
    else {
        panic!("{stale:?}");
    };
    assert_eq!(*path, left);

    let (result, _) = run(&pc, &job, &findings, CancellationToken::new()).await;
    result.unwrap();
    assert!(key.exists());
}

#[tokio::test]
async fn exclusions_of_the_config_are_used() {
    let mut pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    pc.write(r"{APPDATA}\App\b.tmp", b"content");
    let findings = [pc.set(r"{APPDATA}\App")];
    pc.config.scan.exclude_globs = vec!["*.tmp".to_owned()];
    let (result, events) = run(&pc, &pc.job(), &findings, CancellationToken::new()).await;
    let saved = contents(&result.unwrap().output_path);
    assert_saved(&saved, &[&findings[0]], &[".tmp"]);
    assert!(!events.iter().any(|e| matches!(e, Event::Issue { .. })));

    // As in the scan, bad globs are reported and only the built-in exclusions are used.
    pc.env.user_name = "maxim".to_owned();
    pc.config.scan.exclude_globs = vec!["maxim [".to_owned(), "*.tmp".to_owned()];
    let (result, events) = run(&pc, &pc.job(), &findings, CancellationToken::new()).await;
    let saved = contents(&result.unwrap().output_path);
    assert_saved(&saved, &[&findings[0]], &[]);
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::Issue { issue }
        if issue.message_key == "issue.scan.bad_exclude_globs"
            && issue.message_args["error"].contains("<redacted> ["))));
}
