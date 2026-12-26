use std::path::PathBuf;

use sk_core::model::Target;
use sk_core::template::PathTemplate;

use super::*;
use crate::reports::tests::{report, Scans, OTHER, OWN};
use crate::reports::SUMMARY;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn finding_id(folder: &str) -> FindingId {
    FindingId::for_target(&Target::FileSet {
        root: PathTemplate::parse(folder).unwrap(),
        resolved: PathBuf::new(),
        include: vec![],
        exclude: vec![],
    })
}

#[test]
fn a_scan_is_read_by_its_owner_only() {
    let scans = Scans::new();
    let own = report(1, Some(OWN));
    scans.put(&own);
    scans.put(&report(2, None));
    let read = |owner: &str, n| read_scan(scans.dir(), owner, id(n)).unwrap();
    assert_eq!(read(OWN, 1), Some(own));
    assert_eq!(read(OTHER, 1), None);
    assert_eq!(read(OWN, 2), None, "without a tag");
    assert_eq!(read(OWN, 3), None, "there is none");
    let missing = scans.dir().join("missing");
    assert_eq!(read_scan(&missing, OWN, id(1)).unwrap(), None);
}

/// The summary is ours, the report is not: it does not matter how that came about.
#[test]
fn the_report_itself_decides() {
    let scans = Scans::new();
    scans.put_own([1, 2]);
    let write = |n, report: &ScanReport| write_json(&scans.path(n, REPORT), report).unwrap();
    write(1, &report(1, Some(OTHER)));
    write(2, &report(7, Some(OWN)));
    for n in [1, 2] {
        assert_eq!(read_scan(scans.dir(), OWN, id(n)).unwrap(), None);
    }
}

#[test]
fn a_damaged_or_newer_report_is_an_error_and_stays() {
    let scans = Scans::new();
    scans.put_own(1..=3);
    let newer = ScanReport {
        schema_version: ScanReport::SCHEMA_VERSION + 1,
        ..report(1, Some(OWN))
    };
    write_json(&scans.path(1, REPORT), &newer).unwrap();
    std::fs::write(scans.path(2, REPORT), "{\"schema_version\": 1").unwrap();
    std::fs::write(scans.path(3, REPORT), [0xFF, 0xFE]).unwrap();
    let before = scans.names();
    for n in 1..=3 {
        read_scan(scans.dir(), OWN, id(n)).unwrap_err();
    }
    assert_eq!(scans.names(), before);
}

#[test]
fn a_selection_is_read_as_it_was_saved() {
    let scans = Scans::new();
    scans.put_own([1]);
    let selections = [
        BTreeSet::from([finding_id("{HOME}\\a"), finding_id("{HOME}\\b")]),
        BTreeSet::from([finding_id("{HOME}\\c")]),
        // Nothing selected is not the same as nothing saved.
        BTreeSet::new(),
    ];
    for selection in &selections {
        save_selection(scans.dir(), id(1), selection).unwrap();
        let saved = read_selection(scans.dir(), id(1)).unwrap();
        assert_eq!(saved.as_ref(), Some(selection));
    }
    assert_eq!(scans.names().len(), 3, "no temporary file is left");

    assert_eq!(read_selection(scans.dir(), id(2)).unwrap(), None);
    std::fs::write(scans.path(1, SELECTION), "[\"0123").unwrap();
    read_selection(scans.dir(), id(1)).unwrap_err();
}

#[test]
fn a_selection_is_not_saved_without_its_report() {
    let scans = Scans::new();
    write_json(&scans.path(1, SUMMARY), &0).unwrap();
    std::fs::create_dir(scans.path(2, REPORT)).unwrap();
    let before = scans.names();
    for n in [1, 2] {
        save_selection(scans.dir(), id(n), &BTreeSet::new()).unwrap();
    }
    assert_eq!(scans.names(), before);
    // The drive with the reports is unplugged: they are not removed, so try again later.
    let missing = scans.dir().join("missing");
    save_selection(&missing, id(1), &BTreeSet::new()).unwrap_err();
}

#[test]
fn a_failed_write_keeps_the_saved_selection() {
    let scans = Scans::new();
    scans.put_own([1]);
    let old = BTreeSet::from([finding_id("{HOME}\\a")]);
    save_selection(scans.dir(), id(1), &old).unwrap();
    // The name of the temporary file is taken.
    std::fs::create_dir(scans.path(1, ".selection.json.tmp")).unwrap();
    save_selection(scans.dir(), id(1), &BTreeSet::new()).unwrap_err();
    assert_eq!(read_selection(scans.dir(), id(1)).unwrap(), Some(old));
}

/// A selection is written while a cleanup removes the scan: whoever is faster, no selection
/// stays without its report.
#[test]
fn a_cleanup_during_a_write_leaves_no_selection() {
    let scans = Scans::new();
    for n in 1..=50 {
        scans.put_own([n]);
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                // Either may fail on a file that the other has open.
                let _ = save_selection(scans.dir(), id(n), &BTreeSet::new());
            });
            start.wait();
            let _ = cleanup::remove(scans.dir(), id(n));
        });
        let left = |suffix| scans.path(n, suffix).exists();
        assert!(!left(SELECTION) || left(REPORT), "{n}");
    }
}
