//! Findings and reports for tests, without a scan.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sk_core::env::Environment;
use sk_core::model::{
    Category, CollectorToggles, EnvironmentSnapshot, Evidence, EvidenceSource, Finding, FindingId,
    FolderSummary, LlmMode, ScanOptionsSnapshot, ScanReport, Sensitivity, Target, TargetStats,
    Totals,
};
use sk_core::template::PathTemplate;
use time::OffsetDateTime;
use uuid::Uuid;

/// A folder that is not recommended.
pub fn finding(template: &str, category: Category) -> Finding {
    let target = Target::FileSet {
        root: PathTemplate::parse(template).unwrap(),
        resolved: PathBuf::new(),
        include: vec![],
        exclude: vec![],
    };
    Finding {
        id: FindingId::for_target(&target),
        target,
        category,
        app: None,
        title: template.to_owned(),
        evidence: vec![Evidence {
            source: EvidenceSource::User,
            message_key: "evidence.test".to_owned(),
            message_args: BTreeMap::new(),
            confidence: 1.0,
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

/// [`finding`] with a size.
pub fn sized(template: &str, category: Category, total_bytes: u64) -> Finding {
    Finding {
        stats: Some(TargetStats {
            total_bytes,
            file_count: 1,
            dir_count: 0,
            newest_mtime: None,
            oldest_mtime: None,
            locked_files: 0,
            cloud_only_bytes: 0,
            cloud_only_files: 0,
            largest_file_bytes: None,
            truncated: false,
        }),
        ..finding(template, category)
    }
}

/// The report of a scan that found `findings`.
pub fn report(findings: Vec<Finding>) -> ScanReport {
    let env = Environment::fake(Path::new("/fake"));
    ScanReport {
        schema_version: ScanReport::SCHEMA_VERSION,
        scan_id: Uuid::new_v4(),
        app_version: "1.0.0".to_owned(),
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
    }
}

/// The summary of the unknown folder `template`.
pub fn summary(template: &str) -> FolderSummary {
    FolderSummary {
        path: PathTemplate::parse(template).unwrap(),
        total_bytes: 1,
        file_count: 1,
        dir_count: 0,
        max_depth: 0,
        newest_mtime: None,
        oldest_mtime: None,
        ext_histogram: vec![],
        sample_names: vec![],
        top_children: vec![],
        markers: vec![],
        truncated: false,
    }
}
