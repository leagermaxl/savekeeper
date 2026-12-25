//! «Добавить папку…» (SPEC-09 T-09-11): `ScanPipeline::evaluate_single` and
//! `ScanPipeline::insert_user_finding`, a test for every row of the table of SPEC-11 §4.13
//! except the refusals. On `MemFs`, without drives, network or registry.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

mod evaluate;
mod insert;
mod losses;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sk_core::env::Environment;
use sk_core::model::{Category, Evidence, EvidenceSource, Finding, FindingId, Sensitivity, Target};
use sk_core::template::PathTemplate;
use sk_scan::MemFs;

fn root() -> &'static Path {
    Path::new(if cfg!(windows) { r"C:\fake" } else { "/fake" })
}

fn env() -> Environment {
    let mut env = Environment::fake(root());
    // No scan of the drives of this machine.
    env.drives.clear();
    env
}

/// `rel` (`/`-separated) under the root of the fake environment.
fn at(rel: &str) -> PathBuf {
    rel.split('/').fold(root().to_path_buf(), |p, c| p.join(c))
}

/// Files of 100 bytes.
fn files(paths: &[&str]) -> MemFs {
    let mut fs = MemFs::new();
    for path in paths {
        fs.add_file(at(path).to_str().unwrap(), 100, "-1d", None);
    }
    fs
}

fn file_set(rel: &str, include: &[&str], exclude: &[&str]) -> Target {
    let strings = |globs: &[&str]| globs.iter().map(|g| (*g).to_owned()).collect();
    Target::FileSet {
        root: PathTemplate::from_path(&at(rel), &env()),
        resolved: at(rel),
        include: strings(include),
        exclude: strings(exclude),
    }
}

/// A finding of the rule `title`.
fn finding(title: &str, target: Target, category: Category) -> Finding {
    Finding {
        id: FindingId::for_target(&target),
        target,
        category,
        app: None,
        title: title.to_owned(),
        evidence: vec![Evidence {
            source: EvidenceSource::Rule {
                rule_id: title.to_owned(),
            },
            message_key: "evidence.rule_match".to_owned(),
            message_args: BTreeMap::new(),
            confidence: 0.95,
            importance: None,
        }],
        stats: None,
        sensitivity: Sensitivity::None,
        score: None,
        default_selected: false,
        requires_elevation: false,
        tags: vec![],
        children: vec![],
        notes_key: None,
    }
}

fn globs(f: &Finding) -> (&[String], &[String]) {
    match &f.target {
        Target::FileSet {
            include, exclude, ..
        } => (include, exclude),
        other => panic!("{other:?}"),
    }
}
