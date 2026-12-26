//! Tests of [`super`]: the tables of SPEC-11 §4.18.

use std::collections::BTreeMap;

use serde_json::json;
use sk_core::model::{IssueSeverity, ScanIssue};

use super::*;

use ScanStage::{Ai, Folders, Known, Sizes};
use StageStatus::{Done, Pending, Running, Skipped};

fn options(collectors: CollectorToggles, llm: LlmMode) -> ScanOptions {
    ScanOptions {
        collectors,
        llm,
        ..ScanOptions::default()
    }
}

/// A scan and its clock, in seconds from the start.
struct Scan {
    progress: ScanProgress,
    start: Instant,
    now: Instant,
}

impl Scan {
    fn new(options: &ScanOptions) -> Self {
        let start = Instant::now();
        Self {
            progress: ScanProgress::new(options, start),
            start,
            now: start,
        }
    }

    /// A scan with all four stages.
    fn full() -> Self {
        Self::new(&options(CollectorToggles::default(), LlmMode::Cloud))
    }

    fn at(&mut self, seconds: u64) -> &mut Self {
        self.now = self.start + Duration::from_secs(seconds);
        self
    }

    fn event(&mut self, event: Event) -> &mut Self {
        self.progress.apply(&event, self.now);
        self
    }

    fn started(&mut self, phase: ScanPhase) -> &mut Self {
        self.event(Event::PhaseStarted { phase })
    }

    fn finished(&mut self, phase: ScanPhase) -> &mut Self {
        self.event(Event::PhaseFinished {
            phase,
            elapsed_ms: 1,
        })
    }

    fn count(&mut self, phase: ScanPhase, done: u64, total: Option<u64>, folder: &str) {
        self.event(Event::Progress {
            phase,
            done,
            total,
            current: Some(folder.to_owned()),
        });
    }

    fn issue(&mut self, key: &str) -> &mut Self {
        self.event(Event::Issue {
            issue: ScanIssue {
                severity: IssueSeverity::Info,
                source: "test".to_owned(),
                path: None,
                message_key: key.to_owned(),
                message_args: BTreeMap::new(),
            },
        })
    }

    fn snapshot(&self) -> ScanProgressDto {
        self.progress.snapshot(JobId::nil(), self.now)
    }

    fn statuses(&self) -> Vec<StageStatus> {
        self.snapshot().stages.iter().map(|it| it.status).collect()
    }

    fn stage(&self, stage: ScanStage) -> ScanStageDto {
        let stages = self.snapshot().stages;
        stages.into_iter().find(|it| it.stage == stage).unwrap()
    }
}

#[test]
fn stages_of_every_combination() {
    for bits in 0..16u8 {
        let on = |bit: u8| bits & (1 << bit) != 0;
        let collectors = CollectorToggles {
            rules: on(0),
            games: on(1),
            system: on(2),
            heuristics: on(3),
        };
        for llm in [LlmMode::Off, LlmMode::Local, LlmMode::Cloud] {
            let mut expected = Vec::new();
            if bits & 0b111 != 0 {
                expected.push(Known);
            }
            if on(3) {
                expected.push(Folders);
            }
            expected.push(Sizes);
            if on(3) && llm != LlmMode::Off {
                expected.push(Ai);
            }
            let snapshot = Scan::new(&options(collectors, llm)).snapshot();
            let stages: Vec<_> = snapshot.stages.iter().map(|it| it.stage).collect();
            assert_eq!(stages, expected, "{collectors:?} {llm:?}");
            assert_eq!(snapshot.known, collectors);
        }
    }
}

#[test]
fn phases_move_the_stages() {
    let mut scan = Scan::full();
    assert_eq!(scan.statuses(), [Pending, Pending, Pending, Pending]);
    for (phase, during, after) in [
        (
            ScanPhase::Environment,
            [Running, Pending, Pending, Pending],
            // The first stage is not over: `Collect` belongs to it too.
            [Running, Pending, Pending, Pending],
        ),
        (
            ScanPhase::Collect,
            [Running, Pending, Pending, Pending],
            [Done, Pending, Pending, Pending],
        ),
        (
            ScanPhase::Heuristics,
            [Done, Running, Pending, Pending],
            [Done, Done, Pending, Pending],
        ),
        (
            ScanPhase::Measure,
            [Done, Done, Running, Pending],
            [Done, Done, Done, Pending],
        ),
        (
            ScanPhase::Classify,
            [Done, Done, Done, Running],
            // There was nothing to analyze: not a single `Progress`.
            [Done, Done, Done, Done],
        ),
    ] {
        assert_eq!(scan.started(phase).statuses(), during, "{phase:?}");
        assert_eq!(scan.finished(phase).statuses(), after, "{phase:?}");
        assert_eq!(scan.snapshot().state, ScanRunState::Running);
    }
    for phase in [ScanPhase::Score, ScanPhase::Done] {
        scan.started(phase);
        assert_eq!(scan.snapshot().state, ScanRunState::Finishing);
        scan.finished(phase);
        assert_eq!(scan.snapshot().state, ScanRunState::Finishing);
        assert_eq!(scan.statuses(), [Done, Done, Done, Done]);
    }
}

/// The engine goes through all phases, whatever is switched on.
#[test]
fn phases_without_a_stage() {
    let only = |rules, heuristics| CollectorToggles {
        rules,
        games: false,
        system: false,
        heuristics,
    };
    let run = |collectors, phases: &[ScanPhase]| {
        let mut scan = Scan::new(&options(collectors, LlmMode::Local));
        for phase in phases {
            scan.started(*phase).finished(*phase);
        }
        scan
    };
    let first = [ScanPhase::Environment, ScanPhase::Collect];

    // The environment belongs to the first stage there is.
    let scan = run(only(false, true), &first);
    assert_eq!(scan.statuses(), [Running, Pending, Pending]);

    let up_to_folders = [first[0], first[1], ScanPhase::Heuristics];
    let mut scan = run(only(true, false), &up_to_folders);
    assert_eq!(scan.statuses(), [Done, Pending]);
    for phase in [ScanPhase::Measure, ScanPhase::Classify] {
        scan.started(phase).finished(phase);
        assert_eq!(scan.statuses(), [Done, Done]);
    }
}

#[test]
fn numbers_and_folders() {
    let mut scan = Scan::full();
    // Rules and their ids are not for the user.
    scan.started(ScanPhase::Collect);
    scan.count(ScanPhase::Collect, 12, Some(300), "chrome");
    let known = scan.stage(Known);
    assert_eq!((known.done, known.total, known.current), (None, None, None));
    scan.finished(ScanPhase::Collect);

    for (phase, stage, total) in [
        (ScanPhase::Heuristics, Folders, None),
        (ScanPhase::Measure, Sizes, Some(40)),
        (ScanPhase::Classify, Ai, Some(40)),
    ] {
        scan.started(phase);
        scan.count(phase, 7, total, r"{HOME}\a");
        let shown = |status, done, current: Option<&str>| ScanStageDto {
            stage,
            status,
            done: Some(done),
            total,
            current: current.map(str::to_owned),
        };
        assert_eq!(scan.stage(stage), shown(Running, 7, Some(r"{HOME}\a")));
        // Every heuristic counts from zero (until T-07-17), threads may overtake each other.
        scan.count(phase, 3, total, r"{HOME}\b");
        assert_eq!(scan.stage(stage), shown(Running, 7, Some(r"{HOME}\b")));
        scan.count(phase, 20, total, r"{HOME}\c");
        scan.finished(phase);
        assert_eq!(scan.stage(stage), shown(Done, 20, None));
        // Too late.
        scan.count(phase, 21, total, r"{HOME}\d");
        assert_eq!(scan.stage(stage), shown(Done, 20, None));
    }
}

#[test]
fn ai_is_skipped_for_every_reason() {
    let classify = |key: &str| {
        let mut scan = Scan::full();
        scan.started(ScanPhase::Classify).issue(key);
        scan.finished(ScanPhase::Classify);
        let status = scan.stage(Ai).status;
        // The end of the scan does not make it «done».
        scan.started(ScanPhase::Score);
        assert_eq!(scan.stage(Ai).status, status);
        status
    };
    for key in [
        "llm.cloud_declined",
        "llm.unreachable",
        "llm.model_missing",
        "llm.auth_failed",
        "llm.no_api_key",
    ] {
        assert_eq!(classify(key), Skipped, "{key}");
    }
    for key in [
        "llm.phase_timeout",
        "llm.limit_reached",
        "llm.bad_json",
        // The answers are not kept for the next scan, but this one has them.
        "llm.cache_error",
    ] {
        assert_eq!(classify(key), Done, "{key}");
    }

    // Only what comes from this phase.
    let mut scan = Scan::full();
    scan.started(ScanPhase::Measure).issue("llm.unreachable");
    scan.finished(ScanPhase::Measure);
    scan.started(ScanPhase::Classify);
    scan.count(ScanPhase::Classify, 0, Some(0), "");
    scan.finished(ScanPhase::Classify);
    assert_eq!(scan.statuses(), [Pending, Pending, Done, Done]);
}

#[test]
fn found_is_a_sum() {
    let mut scan = Scan::full();
    assert_eq!(scan.snapshot().found, None);
    scan.event(Event::FindingsAdded { count: 5 });
    scan.event(Event::FindingsAdded { count: 7 });
    assert_eq!(scan.snapshot().found, Some(12));
    scan.event(Event::FindingsAdded { count: u32::MAX });
    assert_eq!(scan.snapshot().found, Some(u32::MAX));
}

#[test]
fn the_clock_stops_for_the_question() {
    let mut scan = Scan::full();
    scan.started(ScanPhase::Classify);
    scan.at(10);
    scan.progress.cloud_question(true, scan.now);
    assert_eq!(scan.snapshot().state, ScanRunState::WaitingCloud);
    scan.at(500);
    // Once more: the first moment counts.
    scan.progress.cloud_question(true, scan.now);
    let waiting = scan.snapshot();
    assert_eq!((waiting.elapsed_ms, waiting.slow), (10_000, false));
    assert_eq!(scan.progress.slow_at(scan.now), None);

    scan.progress.cloud_question(false, scan.now);
    scan.at(503);
    let answered = scan.snapshot();
    assert_eq!(answered.state, ScanRunState::Running);
    assert_eq!(answered.elapsed_ms, 13_000);
    // 13 of the 30 seconds without movement are over, the wait does not count.
    assert_eq!(
        scan.progress.slow_at(scan.now),
        Some(scan.start + Duration::from_secs(520))
    );
    scan.progress.cloud_question(false, scan.now);
    assert_eq!(scan.snapshot().elapsed_ms, 13_000);
}

#[test]
fn slow_after_thirty_seconds_without_movement() {
    let mut scan = Scan::full();
    scan.started(ScanPhase::Environment);
    scan.at(20).finished(ScanPhase::Environment);
    // The same stage, and numbers that are not shown.
    scan.started(ScanPhase::Collect);
    scan.count(ScanPhase::Collect, 1, None, "rule");
    scan.event(Event::FindingsAdded { count: 1 });
    scan.issue("x");
    assert!(!scan.at(29).snapshot().slow);
    let slow_at = scan.progress.slow_at(scan.now).unwrap();
    assert_eq!(slow_at, scan.start + Duration::from_secs(30));
    assert!(scan.at(30).snapshot().slow);
    assert_eq!(scan.progress.slow_at(scan.now), None);

    // Every movement counts: a stage, a number, a folder.
    scan.at(31).finished(ScanPhase::Collect);
    assert!(!scan.snapshot().slow);
    assert!(!scan.at(60).started(ScanPhase::Heuristics).snapshot().slow);
    scan.at(89)
        .count(ScanPhase::Heuristics, 1, None, r"{HOME}\a");
    scan.at(118)
        .count(ScanPhase::Heuristics, 1, None, r"{HOME}\b");
    assert!(!scan.at(147).snapshot().slow);
    // The same event again is not a movement.
    scan.count(ScanPhase::Heuristics, 1, None, r"{HOME}\b");
    assert!(scan.at(148).snapshot().slow);

    // There is no step while the results are being prepared.
    scan.started(ScanPhase::Score);
    assert!(!scan.at(500).snapshot().slow);
}

#[test]
fn stopping_and_failed() {
    let mut scan = Scan::full();
    scan.started(ScanPhase::Classify);
    scan.at(5);
    scan.progress.cloud_question(true, scan.now);
    scan.at(8);
    scan.progress.stop(scan.now);
    // The clock goes on, and the scan does not go back to «running».
    scan.at(10).started(ScanPhase::Score);
    let stopping = scan.snapshot();
    assert_eq!(stopping.state, ScanRunState::Stopping);
    assert_eq!(stopping.elapsed_ms, 7_000);

    let mut scan = Scan::full();
    scan.started(ScanPhase::Collect);
    scan.at(3);
    let error = CmdError::new("scan_internal");
    scan.progress.fail(error.clone(), scan.now);
    let failed = scan.at(100).snapshot();
    assert_eq!(failed.state, ScanRunState::Failed { error });
    assert_eq!((failed.elapsed_ms, failed.slow), (3_000, false));
}

#[test]
fn json_for_the_page() {
    let collectors = CollectorToggles {
        rules: false,
        games: false,
        system: false,
        heuristics: true,
    };
    let mut scan = Scan::new(&options(collectors, LlmMode::Off));
    scan.started(ScanPhase::Heuristics);
    scan.at(1)
        .count(ScanPhase::Heuristics, 3, None, r"{HOME}\a");
    assert_eq!(
        serde_json::to_value(scan.snapshot()).unwrap(),
        json!({
            "job": "00000000-0000-0000-0000-000000000000",
            "state": { "kind": "running" },
            "stages": [
                {
                    "stage": "folders", "status": "running",
                    "done": 3, "total": null, "current": r"{HOME}\a",
                },
                {
                    "stage": "sizes", "status": "pending",
                    "done": null, "total": null, "current": null,
                },
            ],
            "known": { "rules": false, "games": false, "system": false, "heuristics": true },
            "found": null,
            "elapsed_ms": 1000,
            "slow": false,
        })
    );
}
