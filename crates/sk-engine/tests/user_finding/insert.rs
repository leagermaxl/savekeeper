//! `ScanPipeline::insert_user_finding`: the rows of «Добавить папку…» (SPEC-11 §4.13).

use std::collections::BTreeSet;
use std::sync::Arc;

use sk_core::config::{Config, ScoringConfig};
use sk_core::model::{
    CollectorToggles, EnvironmentSnapshot, LlmMode, ScanOptionsSnapshot, ScanReport, TargetStats,
    Totals,
};
use sk_engine::{ScanPipeline, UserFindingOutcome};
use sk_score::ScoreInput;
use time::OffsetDateTime;

use super::*;

pub(super) fn stats(bytes: u64) -> TargetStats {
    TargetStats {
        total_bytes: bytes,
        file_count: 1,
        dir_count: 0,
        newest_mtime: None,
        oldest_mtime: None,
        locked_files: 0,
        cloud_only_bytes: 0,
        cloud_only_files: 0,
        largest_file_bytes: None,
        truncated: false,
    }
}

/// A report as the Score phase leaves it, and an empty selection.
pub(super) fn report(findings: Vec<Finding>) -> (ScanReport, BTreeSet<FindingId>) {
    let env = env();
    let now = OffsetDateTime::now_utc();
    let findings = findings
        .into_iter()
        .map(|f| Finding {
            stats: Some(stats(100)),
            ..f
        })
        .collect();
    let input = ScoreInput {
        findings,
        env: &env,
        now,
    };
    let out = sk_score::run(input, &ScoringConfig::default());
    let report = ScanReport {
        schema_version: ScanReport::SCHEMA_VERSION,
        scan_id: Default::default(),
        app_version: String::new(),
        started_at: now,
        finished_at: now,
        environment: EnvironmentSnapshot::from_env(&env),
        options: ScanOptionsSnapshot {
            roots: vec![],
            collectors: CollectorToggles::default(),
            llm: LlmMode::Off,
            max_depth: None,
            drives: None,
            exclude_digest: None,
        },
        findings: out.findings,
        unknown_summaries: vec![],
        issues: vec![],
        totals: out.totals,
        owner: env.owner_tag(),
    };
    (report, BTreeSet::new())
}

/// The folder `rel` as `evaluate_single` returns it.
pub(super) fn user(rel: &str, category: Category) -> Finding {
    let mut f = finding("user", file_set(rel, &[], &[]), category);
    f.evidence[0].source = EvidenceSource::User;
    f.stats = Some(stats(1000));
    f.default_selected = true;
    f
}

/// Inserts with the folders of the file system `fs` and the globs `exclude`.
pub(super) fn insert_on(
    (fs, exclude): (MemFs, &[&str]),
    report: &mut ScanReport,
    selection: &mut BTreeSet<FindingId>,
    finding: Finding,
) -> UserFindingOutcome {
    let mut config = Config::default();
    config.scan.exclude_globs = exclude.iter().map(|g| (*g).to_owned()).collect();
    ScanPipeline::new(Arc::new(config))
        .with_scanner(Arc::new(fs))
        .insert_user_finding(report, selection, finding, &env())
}

/// Inserts a folder that exists.
pub(super) fn insert(
    report: &mut ScanReport,
    selection: &mut BTreeSet<FindingId>,
    finding: Finding,
) -> UserFindingOutcome {
    let mut fs = MemFs::new();
    if let Target::FileSet { resolved, .. } = &finding.target {
        fs.add_dir(resolved.to_str().unwrap());
    }
    insert_on((fs, &[]), report, selection, finding)
}

pub(super) fn by<'a>(report: &'a ScanReport, title: &str) -> &'a Finding {
    let found: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.title == title)
        .collect();
    assert_eq!(found.len(), 1, "{title}: {found:#?}");
    found[0]
}

pub(super) fn is_nested(f: &Finding) -> bool {
    f.tags.iter().any(|t| t == "nested")
}

pub(super) fn added(f: &Finding, also_selected: u32) -> UserFindingOutcome {
    UserFindingOutcome::Added {
        id: f.id.clone(),
        also_selected,
    }
}

/// Every child is in the report and has one parent; exactly the children are
/// tagged `nested`; ids are unique.
pub(super) fn assert_consistent(report: &ScanReport) {
    let ids: BTreeSet<_> = report.findings.iter().map(|f| &f.id).collect();
    assert_eq!(ids.len(), report.findings.len());
    let children: Vec<_> = report.findings.iter().flat_map(|f| &f.children).collect();
    let unique: BTreeSet<_> = children.iter().copied().collect();
    assert_eq!(unique.len(), children.len(), "two parents");
    for f in &report.findings {
        let expected = is_nested(f) || f.tags.iter().any(|t| t == "alternative");
        assert_eq!(unique.contains(&f.id), expected, "{f:#?}");
    }
}

/// «Новая папка».
#[test]
fn a_new_folder_is_added_and_selected() {
    let save = finding("save", file_set("Game", &[], &[]), Category::GameSave);
    let (mut report, mut selection) = report(vec![save]);
    let new = user("Stuff", Category::UserFiles);
    let outcome = insert(&mut report, &mut selection, new.clone());
    assert_eq!(outcome, added(&new, 0));
    assert_eq!(selection, BTreeSet::from([new.id.clone()]));
    // In the order of SPEC-09 §4.8, counted in the totals.
    let titles: Vec<_> = report.findings.iter().map(|f| f.title.as_str()).collect();
    assert_eq!(titles, ["save", "user"]);
    assert_eq!(report.totals.all.count, 2);
    assert_eq!(report.totals.all.selected_bytes, 1100);
    assert_consistent(&report);
}

/// «Такая находка уже есть и берёт всю папку».
#[test]
fn a_finding_of_the_whole_folder_is_selected() {
    for include in [&[][..], &["**"]] {
        let old = finding("old", file_set("Stuff", include, &[]), Category::Cache);
        let id = old.id.clone();
        let (mut report, mut selection) = report(vec![old]);
        let before = report.clone();
        let outcome = insert(
            &mut report,
            &mut selection,
            user("stuff", Category::Unknown),
        );
        assert_eq!(
            outcome,
            UserFindingOutcome::AlreadyListed { id: id.clone() }
        );
        assert_eq!(selection, BTreeSet::from([id]));
        assert_eq!(report, before);
    }
}

/// «Находка есть, но берёт только часть файлов».
#[test]
fn a_partial_finding_gets_the_whole_folder_next_to_it() {
    // Several globs, so that the ids sort both ways; categories that
    // `merge_nested` nests and that it does not.
    for exclude in ["a", "b", "c", "d", "e"] {
        for category in [Category::Unknown, Category::AppData] {
            let old = finding(
                "old",
                file_set("Stuff", &["**"], &[exclude]),
                Category::GameSave,
            );
            let (mut report, mut selection) = report(vec![old]);
            let new = user("Stuff", category);
            let outcome = insert(&mut report, &mut selection, new.clone());
            assert_eq!(outcome, added(&new, 0));
            assert_eq!(selection, BTreeSet::from([new.id.clone()]));
            // A part of the new one: not counted twice.
            assert!(is_nested(by(&report, "old")));
            assert_eq!(report.totals.all.bytes, 1000);
            assert_eq!(globs(by(&report, "user")), (&[][..], &[][..]));
            assert_consistent(&report);

            // Still so after another folder is added.
            insert(&mut report, &mut selection, user2("Other"));
            assert!(is_nested(by(&report, "old")));
            assert_consistent(&report);
        }
    }
}

pub(super) fn user2(rel: &str) -> Finding {
    Finding {
        title: "user2".to_owned(),
        ..user(rel, Category::Unknown)
    }
}

/// The same row, «При том же id она заменяет старую»: the exclude was added
/// by FR-09-03, so the ids are equal.
#[test]
fn a_partial_finding_with_the_same_id_is_replaced() {
    let old = finding("old", file_set("Stuff", &[], &[]), Category::Unknown);
    let save = finding(
        "save",
        file_set("Stuff/Saves", &[], &[]),
        Category::GameSave,
    );
    let (mut report, mut selection) = report(vec![old, save]);
    assert_eq!(globs(by(&report, "old")).1, ["Saves/**"]);

    let new = user("Stuff", Category::UserFiles);
    assert_eq!(new.id, by(&report, "old").id);
    let outcome = insert(&mut report, &mut selection, new.clone());
    assert_eq!(outcome, added(&new, 1));
    assert_eq!(report.findings.len(), 2);
    assert!(globs(by(&report, "user")).1.is_empty());
    assert!(is_nested(by(&report, "save")));
    assert_consistent(&report);
}

/// «Папка целиком входит в выбранную находку».
#[test]
fn a_folder_saved_by_a_selected_finding_is_not_added() {
    let outer = finding(
        "outer",
        file_set("App", &[], &["Cache/**"]),
        Category::AppData,
    );
    let closest = finding("closest", file_set("App/Data", &[], &[]), Category::AppData);
    let (outer_id, closest_id) = (outer.id.clone(), closest.id.clone());
    let (mut report, mut selection) = report(vec![outer, closest]);
    selection.insert(outer_id.clone());
    let before = (report.clone(), selection.clone());

    let new = user("App/Data/Sub", Category::Unknown);
    let outcome = insert(&mut report, &mut selection, new.clone());
    assert_eq!(
        outcome,
        UserFindingOutcome::AlreadyIncluded { parent: outer_id }
    );
    assert_eq!((report.clone(), selection.clone()), before);

    selection.insert(closest_id.clone());
    let outcome = insert(&mut report, &mut selection, new);
    assert_eq!(
        outcome,
        UserFindingOutcome::AlreadyIncluded { parent: closest_id }
    );
}

/// The same row: «целиком». What the selected finding leaves out, by its own
/// globs or by the global exclusions, is not «уже входит».
#[test]
fn a_folder_saved_in_part_is_added() {
    for (exclude, folder) in [
        ("Cache/**", "App/Cache"),
        ("**/Cache", "App/Data"),
        ("x", "App/node_modules"),
        ("x", "App/node_modules/lib"),
    ] {
        let outer = finding("outer", file_set("App", &[], &[exclude]), Category::AppData);
        let id = outer.id.clone();
        let (mut report, mut selection) = report(vec![outer]);
        selection.insert(id);
        let new = user(folder, Category::AppData);
        let outcome = insert(&mut report, &mut selection, new.clone());
        assert_eq!(outcome, added(&new, 0), "{exclude} {folder}");
        assert!(selection.contains(&new.id));
        assert_consistent(&report);
    }
}

/// «Входит в невыбранную находку».
#[test]
fn a_folder_in_an_unselected_finding_is_nested_and_selected() {
    let outer = finding("outer", file_set("App", &[], &[]), Category::AppData);
    let (mut report, mut selection) = report(vec![outer]);
    let new = user("App/Data", Category::Unknown);
    let outcome = insert(&mut report, &mut selection, new.clone());
    assert_eq!(outcome, added(&new, 0));
    assert_eq!(selection, BTreeSet::from([new.id.clone()]));
    assert!(is_nested(by(&report, "user")));
    assert!(by(&report, "user").default_selected);
    assert_eq!(by(&report, "outer").children, [new.id]);
    assert_consistent(&report);
}

/// «Внутри есть другие находки».
#[test]
fn findings_inside_are_selected_except_alternatives() {
    let set = |title, rel, category| finding(title, file_set(rel, &[], &[]), category);
    let mut repo = set("repo", "Stuff/Repo", Category::DevEnvironment);
    let mut bundle = finding(
        "bundle",
        Target::SystemExport {
            exporter_id: "git-bundle".to_owned(),
            params: serde_json::json!({ "repo": "x" }),
        },
        Category::DevEnvironment,
    );
    bundle.tags = vec!["alternative".to_owned()];
    repo.children = vec![bundle.id.clone()];
    let bundle_id = bundle.id.clone();
    let mut other = set("other", "Stuff/Other", Category::AppConfig);
    other.tags = vec!["alternative".to_owned()];
    let findings = vec![
        set("save", "Stuff/Deep/Saves", Category::GameSave),
        set("cache", "Stuff/Deep/Cache", Category::Cache),
        set("outside", "Stuff2", Category::GameSave),
        repo,
        bundle,
        other,
    ];

    for category in [Category::Unknown, Category::Cache, Category::UserFiles] {
        let (mut report, mut selection) = report(findings.clone());
        selection.insert(by(&report, "repo").id.clone());
        let new = user("Stuff", category);
        let outcome = insert(&mut report, &mut selection, new.clone());
        // `repo` was selected before.
        assert_eq!(outcome, added(&new, 2), "{category:?}");
        let mut selected: Vec<&str> = report
            .findings
            .iter()
            .filter(|f| selection.contains(&f.id))
            .map(|f| f.title.as_str())
            .collect();
        selected.sort_unstable();
        assert_eq!(selected, ["cache", "repo", "save", "user"]);
        assert!(by(&report, "repo").children.contains(&bundle_id));

        // FR-09-03: an unimportant folder does not hold the important ones.
        let absorbs = category == Category::UserFiles;
        assert_eq!(is_nested(by(&report, "save")), absorbs);
        assert_eq!(globs(by(&report, "user")).1.is_empty(), absorbs);
        assert!(is_nested(by(&report, "cache")));
        // Nothing of the folder is lost when the selection is reset.
        for f in &report.findings {
            let part = ["save", "repo", "user"].contains(&f.title.as_str());
            assert!(!part || is_nested(f) || f.default_selected, "{f:#?}");
        }
    }
}

/// A finding taken out of its old parent is judged anew (SPEC-09 §4.7).
#[test]
fn a_finding_that_is_no_longer_nested_gets_its_reason_and_default() {
    let outer = finding("outer", file_set("App", &[], &[]), Category::AppData);
    let mut save = finding(
        "save",
        file_set("App/Data/Saves", &[], &[]),
        Category::GameSave,
    );
    save.requires_elevation = true;
    let (mut report, mut selection) = report(vec![outer, save]);
    assert!(is_nested(by(&report, "save")));

    insert(
        &mut report,
        &mut selection,
        user("App/Data", Category::Unknown),
    );
    let save = by(&report, "save");
    assert_eq!(save.tags, ["needs_elevation"]);
    assert!(save.default_selected, "the user chose its folder");
    assert_eq!(globs(by(&report, "outer")).1, ["Data/Saves/**"]);
    assert_consistent(&report);
    assert_eq!(report.totals.needs_elevation_count, 1);
}

#[test]
fn totals_of_an_empty_report() {
    let (mut report, mut selection) = report(vec![]);
    assert_eq!(report.totals, Totals::default());
    let new = user("Stuff", Category::Unknown);
    insert(&mut report, &mut selection, new);
    assert_eq!(report.totals.all.selected_count, 1);
}
