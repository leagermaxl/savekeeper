//! `estimate` on a real target folder (SPEC-10 §4.6, T-10-03): volume, write access,
//! stale `.partial` backups. Folders are created under `target/tmp`, never in the system
//! temp folder.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sk_backup::{
    estimate, estimate_size, BackupFormat, BackupOptions, BackupRequest, BackupTarget,
    EstimateBlocker, EstimateWarning, Passphrase, RetryPolicy,
};
use sk_core::env::Environment;
use sk_core::model::{
    Category, CollectorToggles, EnvironmentSnapshot, Finding, FindingId, LlmMode,
    ScanOptionsSnapshot, ScanReport, Sensitivity, Target, TargetStats, Totals,
};
use sk_core::template::PathTemplate;
use tempfile::TempDir;
use time::OffsetDateTime;
use uuid::Uuid;

fn temp_dir() -> TempDir {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    fs::create_dir_all(base).unwrap();
    tempfile::Builder::new()
        .prefix("sk-backup-estimate-")
        .tempdir_in(base)
        .unwrap()
}

fn file_set(resolved: &Path, total_bytes: u64) -> Finding {
    let target = Target::FileSet {
        // The id is made of it.
        root: PathTemplate::parse(&format!(
            r"{{APPDATA}}\{}",
            resolved.file_name().unwrap().to_string_lossy()
        ))
        .unwrap(),
        resolved: resolved.to_path_buf(),
        include: vec![],
        exclude: vec![],
    };
    Finding {
        id: FindingId::for_target(&target),
        target,
        category: Category::GameSave,
        app: None,
        title: "Game".to_owned(),
        evidence: vec![],
        stats: Some(TargetStats {
            total_bytes,
            file_count: 1,
            dir_count: 0,
            newest_mtime: None,
            oldest_mtime: None,
            locked_files: 0,
            cloud_only_bytes: 0,
            cloud_only_files: 0,
            largest_file_bytes: Some(total_bytes),
            truncated: false,
        }),
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: true,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

fn request(findings: Vec<Finding>, parent_dir: &Path) -> BackupRequest {
    let env = Environment::fake(parent_dir);
    let selection: BTreeSet<FindingId> = findings.iter().map(|f| f.id.clone()).collect();
    let report = ScanReport {
        schema_version: ScanReport::SCHEMA_VERSION,
        scan_id: Uuid::nil(),
        app_version: "0.1.0".to_owned(),
        started_at: OffsetDateTime::UNIX_EPOCH,
        finished_at: OffsetDateTime::UNIX_EPOCH,
        environment: EnvironmentSnapshot::from_env(&env),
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
    };
    BackupRequest {
        report: Arc::new(report),
        selection,
        target: BackupTarget {
            parent_dir: parent_dir.to_path_buf(),
            name: "backup".to_owned(),
        },
        options: BackupOptions {
            format: BackupFormat::Zip,
            compression_level: 6,
            encryption: None,
            verify: true,
            keep_partial_on_cancel: false,
            retry_locked: RetryPolicy::default(),
        },
    }
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn writable_folder_has_no_blockers_and_no_leftovers() {
    let dir = temp_dir();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    fs::create_dir_all(&source).unwrap();
    fs::create_dir_all(&target).unwrap();

    let est = estimate(&request(vec![file_set(&source, 1000)], &target)).unwrap();
    assert!(est.blockers.is_empty(), "{:?}", est.blockers);
    assert_eq!(est.total_bytes, 1000);
    assert_eq!(est.estimated_archive_bytes, 600);
    assert!(est.free_bytes > 0);
    assert!(
        names(&target).is_empty(),
        "probe file left: {:?}",
        names(&target)
    );
}

/// Free space and file system come from `GetDiskFreeSpaceExW` / `GetVolumeInformationW`.
#[cfg(windows)]
#[test]
fn windows_free_space_and_file_system_of_the_target() {
    let dir = temp_dir();
    let est = estimate(&request(vec![], dir.path())).unwrap();
    assert!(est.free_bytes > 0 && est.free_bytes < u64::MAX, "{est:?}");
    assert_ne!(
        est.fs_kind,
        sk_backup::FsKind::Other(String::new()),
        "{est:?}"
    );
    assert!(est.blockers.is_empty(), "{:?}", est.blockers);

    // Not enough space: require more than the volume has.
    let free = est.free_bytes;
    let huge = file_set(&dir.path().join("src"), free.saturating_mul(4));
    let est = estimate(&request(vec![huge], dir.path())).unwrap();
    assert!(
        est.blockers
            .iter()
            .any(|b| matches!(b, EstimateBlocker::InsufficientSpace { required_bytes } if *required_bytes > free)),
        "{:?}",
        est.blockers
    );
}

/// SPEC-10 §4.6, T-10-16: the numbers do not change when a target is chosen.
#[test]
fn estimate_size_has_the_numbers_of_estimate() {
    let dir = temp_dir();
    // Far more than any drive has, so that `estimate` tells what it requires.
    let mut findings = Vec::new();
    for (i, category) in [
        Category::GameSave,
        Category::AppConfig,
        Category::AppData,
        Category::UserFiles,
        Category::DevEnvironment,
        Category::Unknown,
    ]
    .into_iter()
    .enumerate()
    {
        let mut finding = file_set(&dir.path().join(format!("s{i}")), (1 << 58) + 7);
        finding.category = category;
        findings.push(finding);
    }
    let mut nested = file_set(&dir.path().join("s0").join("nested"), 1000);
    nested.tags.push("nested".to_owned());
    findings[0].children.push(nested.id.clone());
    findings.push(nested);
    let mut unknown = file_set(&dir.path().join("unknown"), 0);
    unknown.stats = None;
    findings.push(unknown);

    let mut req = request(findings, dir.path());
    let not_selected = req.report.findings[1].id.clone();
    assert!(req.selection.remove(&not_selected));
    let mut required = BTreeSet::new();
    for format in [BackupFormat::Zip, BackupFormat::Dir] {
        for level in [0, 1, 6, 9] {
            for encrypt in [false, true] {
                req.options.format = format;
                req.options.compression_level = level;
                req.options.encryption = encrypt.then(|| Passphrase::from("long enough"));
                let size = estimate_size(&req.report, &req.selection, format, level, encrypt);
                let est = estimate(&req).unwrap();
                assert_eq!(size.total_bytes, est.total_bytes);
                assert_eq!(size.file_count, est.file_count);
                assert_eq!(size.estimated_archive_bytes, est.estimated_archive_bytes);
                assert_eq!(
                    (size.total_bytes, size.file_count),
                    (5 * ((1 << 58) + 7), 5)
                );
                let needed = est.blockers.iter().find_map(|b| match b {
                    EstimateBlocker::InsufficientSpace { required_bytes } => Some(*required_bytes),
                    _ => None,
                });
                // Free space is not known elsewhere.
                if cfg!(windows) {
                    assert_eq!(needed, Some(size.required_bytes));
                }
                required.insert(size.required_bytes);
            }
        }
    }
    // Zip stored or compressed, each plain or encrypted, and a folder.
    assert_eq!(required.len(), 5);
}

#[test]
fn missing_folder_is_not_writable() {
    let dir = temp_dir();
    let est = estimate(&request(vec![], &dir.path().join("missing"))).unwrap();
    assert_eq!(est.blockers, [EstimateBlocker::NotWritable]);
    assert_eq!(est.free_bytes, 0);
}

#[test]
fn target_inside_a_selected_source() {
    let dir = temp_dir();
    let source = dir.path().join("source");
    let target = source.join("backups");
    fs::create_dir_all(&target).unwrap();
    let finding = file_set(&source, 10);
    let est = estimate(&request(vec![finding.clone()], &target)).unwrap();
    assert_eq!(
        est.blockers,
        [EstimateBlocker::TargetInsideSource {
            finding: finding.id
        }]
    );
}

#[test]
fn stale_partial_backups_are_reported() {
    let dir = temp_dir();
    let target = dir.path();
    fs::write(target.join("SaveKeeper-PC-20260101-1200.zip.partial"), b"x").unwrap();
    fs::write(target.join("other.zip.age.partial"), b"x").unwrap();
    fs::create_dir(target.join("folder.partial")).unwrap();
    fs::write(target.join("folder.partial").join("entries.jsonl"), b"").unwrap();
    // The temporary folder of a crashed backup may hold Wi-Fi keys.
    let exports = target.join("b.tmp-2.partial").join("exports");
    fs::create_dir_all(&exports).unwrap();
    fs::write(exports.join("key.xml"), b"x").unwrap();
    fs::create_dir(target.join("empty.tmp.partial")).unwrap();
    // Not backups: an empty `.partial` folder and an unrelated `.partial` file.
    fs::create_dir(target.join("empty.partial")).unwrap();
    fs::write(target.join("download.partial"), b"x").unwrap();

    let est = estimate(&request(vec![], target)).unwrap();
    let stale: Vec<PathBuf> = est
        .warnings
        .iter()
        .filter_map(|w| match w {
            EstimateWarning::StalePartial { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    let mut expected = vec![
        target.join("SaveKeeper-PC-20260101-1200.zip.partial"),
        target.join("folder.partial"),
        target.join("b.tmp-2.partial"),
        target.join("other.zip.age.partial"),
    ];
    expected.sort();
    assert_eq!(stale, expected);
}
