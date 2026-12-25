//! `EstimateWarning::ExclusionsChanged` (SPEC-10 §4.6, T-10-17).

use std::fs;
use std::sync::Arc;

use sk_backup::{BackupEstimate, EstimateWarning};
use sk_core::config::ScanConfig;
use sk_core::model::{Finding, Sensitivity};

use crate::ids;
use crate::pc::Pc;

fn globs(globs: &[&str]) -> Vec<String> {
    globs.iter().map(ToString::to_string).collect()
}

fn digest(list: &[&str]) -> Option<String> {
    let config = ScanConfig {
        exclude_globs: globs(list),
        ..ScanConfig::default()
    };
    Some(config.exclude_digest())
}

/// The estimate of `pc` for a report with `exclude_digest`.
fn estimate(pc: &Pc, findings: &[Finding], exclude_digest: Option<String>) -> BackupEstimate {
    let mut report = pc.report(findings);
    Arc::make_mut(&mut report).options.exclude_digest = exclude_digest;
    let job = pc.job();
    let request = job.request(report, ids(findings), pc.backup_target());
    job.estimate(&request).unwrap()
}

fn is_changed(warning: &EstimateWarning) -> bool {
    matches!(warning, EstimateWarning::ExclusionsChanged)
}

#[test]
fn only_other_exclusions_are_a_warning() {
    let mut pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let findings = [pc.set(r"{APPDATA}\App")];
    for (scanned, now, expected) in [
        (digest(&["*.tmp"]), &["*.tmp", "*.log"][..], true),
        (digest(&["*.tmp", "*.log"]), &["*.tmp"], true),
        // The first one is added, the last one is removed.
        (digest(&[]), &["*.tmp"], true),
        (digest(&["*.tmp"]), &[], true),
        (digest(&[]), &[], false),
        (digest(&["*.tmp", "*.log"]), &["*.tmp", "*.log"], false),
        (
            digest(&["*.tmp", "*.log"]),
            &["*.log", " *.tmp ", ""],
            false,
        ),
        // A report of an older version.
        (None, &["*.tmp"], false),
        (None, &[], false),
    ] {
        pc.config.scan.exclude_globs = globs(now);
        let estimate = estimate(&pc, &findings, scanned.clone());
        let found = estimate.warnings.iter().filter(|w| is_changed(w)).count();
        assert_eq!(found, usize::from(expected), "{scanned:?} {now:?}");
        assert!(estimate.blockers.is_empty(), "{:?}", estimate.blockers);
    }
}

/// Also after the leftovers in the data folder, which `BackupJob` adds itself.
#[test]
fn the_warning_is_the_last_one() {
    let mut pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let mut finding = pc.set(r"{APPDATA}\App");
    finding.sensitivity = Sensitivity::High;
    finding.stats = None;
    let left = pc.data().join("backup.tmp.partial");
    fs::create_dir_all(left.join("exports")).unwrap();
    pc.config.scan.exclude_globs = globs(&["*.tmp"]);

    let warnings = estimate(&pc, &[finding], digest(&[])).warnings;
    let position = |is: fn(&EstimateWarning) -> bool| warnings.iter().position(is).unwrap();
    position(|w| matches!(w, EstimateWarning::Sensitive { .. }));
    position(|w| matches!(w, EstimateWarning::UnknownSize { .. }));
    let stale = position(|w| matches!(w, EstimateWarning::StalePartial { .. }));
    assert_eq!(stale, warnings.len() - 2, "{warnings:?}");
    assert_eq!(position(is_changed), warnings.len() - 1, "{warnings:?}");
}
