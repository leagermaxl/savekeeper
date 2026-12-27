use std::collections::BTreeSet;

use sk_core::env::Environment;
use sk_core::model::{
    CollectorToggles, EnvironmentSnapshot, LlmMode, ScanOptionsSnapshot, ScanReport, Totals,
};
use tempfile::TempDir;

use super::cleanup::KEEP_REPORTS;
use super::*;

pub(super) const OWN: &str = "00000000000000aa";
pub(super) const OTHER: &str = "00000000000000bb";

/// Report number `n`, finished at second `n`.
pub(super) fn report(n: u128, owner: Option<&str>) -> ScanReport {
    let at = OffsetDateTime::from_unix_timestamp(i64::try_from(n).unwrap()).unwrap();
    ScanReport {
        schema_version: ScanReport::SCHEMA_VERSION,
        scan_id: Uuid::from_u128(n),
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
        findings: vec![],
        unknown_summaries: vec![],
        issues: vec![],
        totals: Totals::default(),
        owner: owner.map(str::to_owned),
    }
}

pub(super) struct Scans(TempDir);

impl Scans {
    pub(super) fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    pub(super) fn dir(&self) -> &Path {
        self.0.path()
    }

    pub(super) fn path(&self, n: u128, suffix: &str) -> PathBuf {
        file(self.dir(), Uuid::from_u128(n), suffix)
    }

    /// Writes the report, its summary and a selection, without a cleanup.
    pub(super) fn put(&self, report: &ScanReport) {
        write_json(&file(self.dir(), report.scan_id, REPORT), report).unwrap();
        let summary = file(self.dir(), report.scan_id, SUMMARY);
        write_json(&summary, &ScanSummary::of(report)).unwrap();
        std::fs::write(file(self.dir(), report.scan_id, SELECTION), "[]").unwrap();
    }

    pub(super) fn put_own(&self, numbers: impl IntoIterator<Item = u128>) {
        for n in numbers {
            self.put(&report(n, Some(OWN)));
        }
    }

    pub(super) fn names(&self) -> BTreeSet<String> {
        std::fs::read_dir(self.dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// Whether report `n` is there: with everything or not at all.
    fn has(&self, n: u128) -> bool {
        let found = [REPORT, SUMMARY, SELECTION].map(|s| self.path(n, s).exists());
        assert!(found.iter().all(|f| *f == found[0]), "{n}: {found:?}");
        found[0]
    }

    fn listed(&self, owner: &str) -> Vec<u128> {
        let scans = list_scans(self.dir(), owner);
        scans.iter().map(|s| s.scan_id.as_u128()).collect()
    }
}

#[test]
fn save_writes_the_report_and_its_summary() {
    let scans = Scans::new();
    let report = report(7, Some(OWN));
    let path = save(scans.dir(), &report).unwrap();
    assert_eq!(path, scans.path(7, REPORT));
    let saved = std::fs::read_to_string(path).unwrap();
    assert_eq!(ScanReport::from_json(&saved).unwrap(), report);
    let summary: serde_json::Value =
        serde_json::from_slice(&std::fs::read(scans.path(7, SUMMARY)).unwrap()).unwrap();
    assert_eq!(
        summary,
        serde_json::json!({
            "scan_id": "00000000-0000-0000-0000-000000000007",
            "finished_at": "1970-01-01T00:00:07Z",
            "findings": 0,
            "owner": OWN,
        })
    );
    // No temporary files are left.
    assert_eq!(scans.names().len(), 2);
}

/// A new scan would remove the oldest report here.
#[test]
fn a_changed_scan_replaces_only_itself() {
    let scans = Scans::new();
    scans.put_own(1..=12);
    let mut changed = report(2, Some(OWN));
    changed.app_version = "changed".to_owned();
    save_changed_scan(scans.dir(), &changed).unwrap();
    let id = changed.scan_id;
    assert_eq!(read_scan(scans.dir(), OWN, id).unwrap(), Some(changed));
    assert!((1..=12).all(|n| scans.has(n)));
    assert_eq!(scans.names().len(), 36, "no temporary files");

    let gone = scans.dir().join("gone");
    assert!(save_changed_scan(&gone, &report(1, Some(OWN))).is_err());
    assert!(!gone.exists());
}

#[test]
fn list_has_only_own_scans_newest_first() {
    let scans = Scans::new();
    scans.put_own([1, 3, 2]);
    scans.put(&report(4, Some(OTHER)));
    scans.put(&report(5, None));
    assert_eq!(scans.listed(OWN), [3, 2, 1]);
    assert_eq!(scans.listed(OTHER), [4]);
    assert_eq!(scans.listed(""), [0u128; 0]);
    assert!(list_scans(&scans.dir().join("missing"), OWN).is_empty());
}

#[test]
fn list_leaves_out_what_is_broken() {
    let scans = Scans::new();
    scans.put_own(1..=8);
    std::fs::remove_file(scans.path(1, REPORT)).unwrap();
    std::fs::remove_file(scans.path(2, SUMMARY)).unwrap();
    std::fs::write(scans.path(3, SUMMARY), "{").unwrap();
    // The summary of another scan.
    std::fs::copy(scans.path(5, SUMMARY), scans.path(4, SUMMARY)).unwrap();
    // Valid, but far too large to be a summary.
    let mut huge = std::fs::read(scans.path(6, SUMMARY)).unwrap();
    huge.splice(1..1, vec![b' '; 100_000]);
    std::fs::write(scans.path(6, SUMMARY), huge).unwrap();
    // A folder in place of the report.
    std::fs::remove_file(scans.path(7, REPORT)).unwrap();
    std::fs::create_dir(scans.path(7, REPORT)).unwrap();
    // The report is not read: a broken one does not matter here.
    std::fs::write(scans.path(8, REPORT), "broken").unwrap();
    std::fs::write(scans.dir().join("notes.summary.json"), "{}").unwrap();
    assert_eq!(scans.listed(OWN), [8, 5]);
}

#[test]
fn ten_reports_stay_and_nothing_of_the_others() {
    let scans = Scans::new();
    scans.put_own(1..=12);
    save(scans.dir(), &report(13, Some(OWN))).unwrap();
    for n in 1..=12 {
        assert_eq!(scans.has(n), n > 3, "{n}");
    }
    assert_eq!(scans.listed(OWN), (4..=13).rev().collect::<Vec<_>>());
    // 9 with a selection, and the new one without.
    assert_eq!(scans.names().len(), 9 * 3 + 2);
}

#[test]
fn others_are_neither_counted_nor_removed() {
    let scans = Scans::new();
    scans.put_own(100..100 + KEEP_REPORTS as u128 - 1);
    for n in 1..=12 {
        scans.put(&report(n, Some(OTHER)));
        scans.put(&report(20 + n, None));
        // A newer version of the program, and reports that are broken.
        let newer = ScanReport {
            schema_version: ScanReport::SCHEMA_VERSION + 1,
            ..report(40 + n, Some(OWN))
        };
        scans.put(&newer);
        scans.put_own([60 + n]);
        std::fs::write(scans.path(60 + n, REPORT), "{\"schema_version\": 1").unwrap();
    }
    let before = scans.names();
    save(scans.dir(), &report(200, Some(OWN))).unwrap();
    assert!(before.is_subset(&scans.names()));

    // One more own report: only the oldest own one goes.
    save(scans.dir(), &report(201, Some(OWN))).unwrap();
    let after = scans.names();
    let removed: Vec<_> = before.difference(&after).collect();
    assert_eq!(removed.len(), 3, "{removed:?}");
    assert!(!scans.has(100));
}

#[test]
fn without_a_tag_nothing_is_removed() {
    let scans = Scans::new();
    for n in 1..=12 {
        scans.put(&report(n, None));
    }
    scans.put_own(20..32);
    let before = scans.names();
    save(scans.dir(), &report(40, None)).unwrap();
    assert!(before.is_subset(&scans.names()));
}

/// Ten scans while the clock was a year ahead, then it was corrected: the scans made
/// after that stay, and those from the future go, the earliest first.
#[test]
fn reports_from_the_future_go_first() {
    let scans = Scans::new();
    let now = OffsetDateTime::now_utc();
    let at = |n: u128, finished_at| ScanReport {
        finished_at,
        ..report(n, Some(OWN))
    };
    let second = |n: u128| time::Duration::seconds(i64::try_from(n).unwrap());
    for n in 1..=10 {
        scans.put(&at(n, now + time::Duration::days(365) + second(n)));
    }
    for n in 11..=22 {
        let normal = at(n, now - time::Duration::hours(1) + second(n));
        scans.put(&normal);
        save(scans.dir(), &normal).unwrap();
        for other in 1..=n {
            assert_eq!(scans.has(other), other + 10 > n, "{other} after {n}");
        }
    }
}

/// The clock was three hours ahead for one scan (two systems on one computer) and was
/// corrected: that scan is the last one made, and it stays next to ten older ones.
#[test]
fn a_clock_some_hours_ahead_is_not_the_future() {
    let scans = Scans::new();
    let now = OffsetDateTime::now_utc();
    scans.put_own(1..=10);
    let ahead = ScanReport {
        finished_at: now + time::Duration::hours(3),
        ..report(11, Some(OWN))
    };
    scans.put(&ahead);
    let next = ScanReport {
        finished_at: now,
        ..report(12, Some(OWN))
    };
    save(scans.dir(), &next).unwrap();
    assert!(scans.has(11) && scans.path(12, REPORT).exists());
    assert!(!scans.has(1) && !scans.has(2) && scans.has(3));
}

/// Another SaveKeeper finished after this scan and saved first: not the future.
#[test]
fn a_report_saved_meanwhile_stays() {
    let scans = Scans::new();
    scans.put_own(1..=10);
    scans.put_own([12]);
    save(scans.dir(), &report(11, Some(OWN))).unwrap();
    assert!(scans.has(12) && !scans.has(1) && !scans.has(2) && scans.has(3));
}

#[test]
fn a_failed_write_leaves_no_temporary_file() {
    let scans = Scans::new();
    // The final name is taken by a folder: the rename fails.
    let taken = scans.path(1, REPORT);
    std::fs::create_dir(&taken).unwrap();
    std::fs::write(taken.join("mine.txt"), "x").unwrap();
    let foreign = scans.path(2, ".json.tmp");
    std::fs::write(&foreign, "x").unwrap();
    assert!(save(scans.dir(), &report(1, Some(OWN))).is_err());
    assert!(taken.join("mine.txt").exists() && foreign.exists());
    assert_eq!(scans.names().len(), 2, "{:?}", scans.names());

    // What a crash left is replaced.
    save(scans.dir(), &report(2, Some(OWN))).unwrap();
    assert!(!foreign.exists() && scans.path(2, REPORT).exists());
}

#[test]
fn a_folder_named_as_the_temporary_file_stays() {
    let scans = Scans::new();
    let path = scans.path(1, REPORT);
    std::fs::write(&path, "before").unwrap();
    let folder = scans.path(1, ".json.tmp");
    std::fs::create_dir(&folder).unwrap();
    assert!(save(scans.dir(), &report(1, Some(OWN))).is_err());
    assert!(folder.is_dir());
    assert_eq!(std::fs::read(&path).unwrap(), b"before");
}

/// Somebody holds the final file: it keeps its content, and the original error comes back.
#[cfg(windows)]
#[test]
fn a_locked_file_keeps_its_content() {
    use std::os::windows::fs::OpenOptionsExt;

    let scans = Scans::new();
    let path = scans.path(1, REPORT);
    std::fs::write(&path, "before").unwrap();
    let mut options = std::fs::OpenOptions::new();
    let lock = options.read(true).share_mode(1).open(&path).unwrap();
    let error = save(scans.dir(), &report(1, Some(OWN))).unwrap_err();
    assert!(error.raw_os_error().is_some(), "{error:?}");
    drop(lock);
    assert_eq!(std::fs::read(&path).unwrap(), b"before");
    assert_eq!(scans.names().len(), 1);
}

/// The clock was wrong: all others are newer.
#[test]
fn the_new_report_is_never_removed() {
    let scans = Scans::new();
    scans.put_own(100..=112);
    save(scans.dir(), &report(1, Some(OWN))).unwrap();
    assert!(scans.path(1, REPORT).exists() && scans.path(1, SUMMARY).exists());
    assert_eq!(
        scans.listed(OWN).len(),
        KEEP_REPORTS,
        "{:?}",
        scans.listed(OWN)
    );
}

#[test]
fn only_names_of_reports_are_considered() {
    let scans = Scans::new();
    scans.put_own(50..=62);
    let json = serde_json::to_string(&report(0xab, Some(OWN))).unwrap();
    let id = Uuid::from_u128(0xab);
    let names = [
        "report.json".to_owned(),
        format!("{}.json", id.simple()),
        format!("{}.json", id.braced()),
        format!("{} (1).json", id),
        format!("{id}.json.bak"),
        format!("{id}.json.tmp"),
        format!("{id}.summary.json"),
        format!("{id}.selection.json"),
        format!("{}.json", id.to_string().to_uppercase()),
    ];
    for name in &names {
        std::fs::write(scans.dir().join(name), &json).unwrap();
    }
    // The content is of another scan than the name says.
    let copy = scans.path(0xcd, REPORT);
    std::fs::write(&copy, &json).unwrap();
    // A folder named as a report.
    let folder = scans.path(0xef, REPORT);
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("mine.txt"), "x").unwrap();

    save(scans.dir(), &report(63, Some(OWN))).unwrap();
    assert!(!scans.has(50) && !scans.has(53) && scans.has(54));
    for name in &names {
        assert!(scans.dir().join(name).exists(), "{name}");
    }
    assert!(copy.exists() && folder.join("mine.txt").exists());
}

/// As a crash or a failure half way leaves it: a report without its summary.
#[test]
fn a_cleanup_cut_short_is_finished_later() {
    let scans = Scans::new();
    scans.put_own(1..=11);
    std::fs::remove_file(scans.path(1, SUMMARY)).unwrap();
    save(scans.dir(), &report(12, Some(OWN))).unwrap();
    assert!(!scans.has(1) && !scans.has(2) && scans.has(3));
}

/// A folder in place of the selection: that report cannot be removed, and stays whole.
#[test]
fn a_failure_keeps_the_report_and_the_scan() {
    let scans = Scans::new();
    scans.put_own(1..=12);
    let folder = scans.path(1, SELECTION);
    std::fs::remove_file(&folder).unwrap();
    std::fs::create_dir(&folder).unwrap();
    save(scans.dir(), &report(13, Some(OWN))).unwrap();
    assert!(scans.has(1), "with its summary");
    assert!(folder.is_dir());
    assert!(!scans.has(2) && !scans.has(3) && scans.has(4));
}

/// Another program holds the selection: no companion is left without a report.
#[cfg(windows)]
#[test]
fn a_locked_selection_keeps_the_report() {
    use std::os::windows::fs::OpenOptionsExt;

    let scans = Scans::new();
    scans.put_own(1..=10);
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(scans.path(1, SELECTION))
        .unwrap();
    save(scans.dir(), &report(11, Some(OWN))).unwrap();
    assert!(scans.path(1, REPORT).exists() && scans.path(1, SELECTION).exists());
    drop(lock);
    save(scans.dir(), &report(12, Some(OWN))).unwrap();
    assert!(!scans.has(1) && !scans.has(2) && scans.has(3));
}

/// `mklink /J` needs no administrator rights.
#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let status = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([link, target])
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(windows)]
#[test]
fn links_are_not_followed() {
    let outside = Scans::new();
    outside.put_own(1..=12);
    let before = outside.names();

    // `scans` itself is a junction: saved, nothing removed.
    let root = tempfile::tempdir().unwrap();
    let link = root.path().join("scans");
    junction(&link, outside.dir());
    save(&link, &report(13, Some(OWN))).unwrap();
    assert!(before.is_subset(&outside.names()));

    // A junction in place of the temporary file.
    let scans = Scans::new();
    let tmp = scans.path(1, ".json.tmp");
    junction(&tmp, outside.dir());
    let before = outside.names();
    save(scans.dir(), &report(1, Some(OWN))).unwrap_err();
    assert!(std::fs::symlink_metadata(&tmp).is_ok());
    assert_eq!(outside.names(), before);

    // A junction in place of a report and of a selection.
    let scans = Scans::new();
    scans.put_own(1..=12);
    let before = outside.names();
    for path in [scans.path(1, REPORT), scans.path(2, SELECTION)] {
        std::fs::remove_file(&path).unwrap();
        junction(&path, outside.dir());
    }
    save(scans.dir(), &report(13, Some(OWN))).unwrap();
    assert!(scans.path(1, REPORT).exists() && scans.path(2, SELECTION).exists());
    assert!(scans.path(2, REPORT).exists());
    assert!(!scans.has(3) && scans.has(4));
    assert_eq!(outside.names(), before);
}

/// Several programs clean up at once: nobody fails, ten are left.
#[test]
fn concurrent_cleanups() {
    let scans = Scans::new();
    scans.put_own(1..=30);
    std::thread::scope(|scope| {
        for n in 31..=34 {
            let dir = scans.dir();
            scope.spawn(move || save(dir, &report(n, Some(OWN))).unwrap());
        }
    });
    for n in 1..=30 {
        assert_eq!(scans.has(n), n > 24, "{n}");
    }
    assert_eq!(scans.listed(OWN), (25..=34).rev().collect::<Vec<_>>());
}
