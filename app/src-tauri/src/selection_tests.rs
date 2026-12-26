//! The totals and the files. What the commands do with them is in `commands/`.

use std::path::Path;
use std::time::Instant;

use sk_core::config::BackupFormat;
use sk_core::model::{Finding, RegHive, Target};

use super::*;
use crate::test_report::{finding, report, sized};

const MIB: u64 = 1 << 20;

fn ids(findings: &[&Finding]) -> BTreeSet<FindingId> {
    findings.iter().map(|finding| finding.id.clone()).collect()
}

/// [`SelectionTotals`] of `selected`, checked against the screen «Backup» (SPEC-10 §4.6).
fn totals(report: &ScanReport, selected: &[&Finding]) -> SelectionTotals {
    let selection = ids(selected);
    let totals = SelectionTotals::of(report, &selection);
    let estimate = sk_backup::estimate_size(report, &selection, BackupFormat::Zip, 6, true);
    assert_eq!(totals.selected_bytes, estimate.total_bytes);
    totals
}

fn count_and_bytes(totals: SelectionTotals) -> (u32, u64) {
    (totals.selected_count, totals.selected_bytes)
}

#[test]
fn a_nested_finding_counts_only_without_its_parent() {
    let mut nested = sized(r"{HOME}\Dev\app", Category::DevEnvironment, 40);
    nested.tags.push("nested".to_owned());
    let mut alternative = sized(r"{HOME}\Dev\bundle", Category::DevEnvironment, 7);
    alternative.tags.push("alternative".to_owned());
    let mut parent = sized(r"{HOME}\Dev", Category::DevEnvironment, 100);
    parent.children = vec![nested.id.clone(), alternative.id.clone()];
    let report = report(vec![parent.clone(), nested.clone(), alternative.clone()]);

    for (selected, expected) in [
        (vec![], (0, 0)),
        (vec![&parent], (1, 100)),
        (vec![&nested], (1, 40)),
        (vec![&parent, &nested], (1, 100)),
        (vec![&alternative], (1, 7)),
        (vec![&parent, &nested, &alternative], (2, 107)),
    ] {
        assert_eq!(count_and_bytes(totals(&report, &selected)), expected);
    }
}

#[test]
fn findings_without_a_size() {
    let with = |target: Target| Finding {
        id: FindingId::for_target(&target),
        target,
        ..finding("{HOME}", Category::SystemSettings)
    };
    let registry = with(Target::Registry {
        hive: RegHive::Hkcu,
        key: r"Software\Test".to_owned(),
        recursive: true,
    });
    let export = with(Target::SystemExport {
        exporter_id: "wifi".to_owned(),
        params: serde_json::Value::Null,
    });
    let folder = finding(r"{HOME}\locked", Category::AppData);
    let huge = sized(r"{HOME}\huge", Category::AppData, u64::MAX);
    let report = report(vec![
        registry.clone(),
        export.clone(),
        folder.clone(),
        huge.clone(),
    ]);
    let selected = totals(&report, &[&registry, &export, &folder]);
    assert_eq!(count_and_bytes(selected), (3, 2 * MIB));
    let selected = totals(&report, &[&registry, &huge]);
    assert_eq!(count_and_bytes(selected), (2, u64::MAX), "no overflow");
}

#[test]
fn sensitive_findings_and_missing_rights() {
    let keys = finding(r"{HOME}\.ssh", Category::Credentials);
    let mut tokens = finding(r"{APPDATA}\tokens", Category::AppConfig);
    tokens.sensitivity = Sensitivity::High;
    let mut system = finding(r"{WINDIR}\fonts", Category::SystemSettings);
    system.requires_elevation = true;
    let mut report = report(vec![keys.clone(), tokens.clone(), system.clone()]);

    let all = [&keys, &tokens, &system];
    let selected = totals(&report, &all);
    assert_eq!(
        (selected.sensitive_selected, selected.elevation_needed),
        (2, 1)
    );
    assert_eq!(totals(&report, &[]), SelectionTotals::default());
    report.environment.is_elevated = true;
    assert_eq!(totals(&report, &all).elevation_needed, 0, "it had them");
}

/// Saves `report` in `dir`, without the summary: nobody looks for the scan here.
fn save(dir: &Path, report: &ScanReport) {
    let json = serde_json::to_vec(report).unwrap();
    std::fs::write(dir.join(format!("{}.json", report.scan_id)), json).unwrap();
}

fn saved(dir: &Path, report: &ScanReport) -> Option<BTreeSet<FindingId>> {
    sk_engine::read_selection(dir, report.scan_id).unwrap()
}

/// Two findings, the first one recommended, in a saved report.
fn scan(dir: &Path) -> (ScanReport, Finding, Finding) {
    let mut first = finding(r"{HOME}\first", Category::UserFiles);
    first.default_selected = true;
    let second = finding(r"{HOME}\second", Category::UserFiles);
    let report = report(vec![first.clone(), second.clone()]);
    save(dir, &report);
    (report, first, second)
}

#[test]
fn a_change_gets_into_the_file_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let (report, _, second) = scan(dir.path());
    let files = SelectionFiles::new(Some(dir.path().to_owned()));
    files.changed(report.scan_id, BTreeSet::new());
    files.changed(report.scan_id, ids(&[&second]));
    // On a busy computer the first one may be written too, but the last one stays.
    let limit = Instant::now() + Duration::from_secs(60);
    while saved(dir.path(), &report) != Some(ids(&[&second])) {
        assert!(Instant::now() < limit, "the change is not written");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Without the tasks of `changed`, which would write in between on a busy computer.
#[test]
fn only_the_newest_change_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (report, first, second) = scan(dir.path());
    let files = SelectionFiles::new(Some(dir.path().to_owned()));
    let id = report.scan_id;
    let newest = || files.0.unsaved().get(&id).cloned();

    let old = files.0.keep(id, ids(&[&first]));
    files.0.keep(id, ids(&[&second]));
    assert!(!files.0.is_newest(id, &old), "its task writes nothing");
    // Even if it is late and writes, it writes the newest.
    files.0.write(id);
    assert_eq!(saved(dir.path(), &report), Some(ids(&[&second])));
    assert_eq!(newest(), None);

    // The same selection again is another change.
    let again = files.0.keep(id, ids(&[&first]));
    assert!(!files.0.is_newest(id, &old) && files.0.is_newest(id, &again));
}

/// Another report is opened, or the program ends, right after a change.
#[test]
fn changes_of_several_scans_are_kept_apart() {
    let dir = tempfile::tempdir().unwrap();
    let (one, first, second) = scan(dir.path());
    let (other, ..) = scan(dir.path());
    let files = SelectionFiles::new(Some(dir.path().to_owned()));
    files.changed(one.scan_id, ids(&[&second]));
    files.changed(other.scan_id, BTreeSet::new());
    // Not from the files: they may be written only later.
    assert_eq!(files.read(&one), ids(&[&second]));
    assert_eq!(files.read(&other), BTreeSet::new());

    files.write_all();
    assert_eq!(saved(dir.path(), &one), Some(ids(&[&second])));
    assert_eq!(saved(dir.path(), &other), Some(BTreeSet::new()));

    // After a restart.
    let files = SelectionFiles::new(Some(dir.path().to_owned()));
    assert_eq!(files.read(&one), ids(&[&second]));
    let (new, ..) = scan(dir.path());
    assert_eq!(files.read(&new), ids(&[&first]), "nothing saved");
}

#[test]
fn a_damaged_selection_gives_the_recommended_one() {
    let dir = tempfile::tempdir().unwrap();
    let (report, first, second) = scan(dir.path());
    let files = SelectionFiles::new(Some(dir.path().to_owned()));
    let path = dir
        .path()
        .join(format!("{}.selection.json", report.scan_id));
    for json in ["", "[\"0123", "{}", "[1]"] {
        std::fs::write(&path, json).unwrap();
        assert_eq!(files.read(&report), ids(&[&first]), "{json}");
    }
    // Findings that are not in the report.
    let foreign = finding(r"{HOME}\foreign", Category::UserFiles);
    let json = serde_json::to_vec(&ids(&[&second, &foreign])).unwrap();
    std::fs::write(&path, json).unwrap();
    assert_eq!(files.read(&report), ids(&[&second]));
}

#[test]
fn a_failed_write_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let (report, _, second) = scan(dir.path());
    let files = SelectionFiles::new(Some(dir.path().to_owned()));
    // The name of the temporary file is taken by a folder.
    let taken = dir
        .path()
        .join(format!("{}.selection.json.tmp", report.scan_id));
    std::fs::create_dir(&taken).unwrap();
    files.changed(report.scan_id, ids(&[&second]));
    files.write_all();
    assert_eq!(saved(dir.path(), &report), None);
    assert_eq!(files.read(&report), ids(&[&second]), "it is not forgotten");

    std::fs::rename(&taken, dir.path().join("free")).unwrap();
    files.write_all();
    assert_eq!(saved(dir.path(), &report), Some(ids(&[&second])));
}

/// The report was removed by a cleanup or could not be saved.
#[test]
fn nothing_is_written_without_a_report() {
    let dir = tempfile::tempdir().unwrap();
    let report = report(vec![]);
    let files = SelectionFiles::new(Some(dir.path().to_owned()));
    files.changed(report.scan_id, BTreeSet::new());
    files.write_all();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    assert!(files.0.unsaved().is_empty());

    let nowhere = SelectionFiles::new(None);
    nowhere.changed(report.scan_id, BTreeSet::new());
    nowhere.write_all();
    assert_eq!(nowhere.read(&report), BTreeSet::new());
}
