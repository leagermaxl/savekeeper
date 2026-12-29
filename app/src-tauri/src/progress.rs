//! What the scan screen shows (SPEC-11 §4.18): a snapshot built from the events of the engine.

use std::time::{Duration, Instant};

use serde::Serialize;
use sk_core::events::{Event, ScanPhase};
use sk_core::model::{CollectorToggles, LlmMode};
use sk_engine::ScanOptions;
use specta::Type;

use crate::error::CmdError;
use crate::jobs::JobId;

/// A step without any movement for this long is «slow».
const SLOW_AFTER: Duration = Duration::from_secs(30);

/// Issues of the `Classify` phase that mean the AI analysis was skipped.
const AI_SKIPPED: [&str; 5] = [
    "llm.cloud_declined",
    "llm.unreachable",
    "llm.model_missing",
    "llm.auth_failed",
    "llm.no_api_key",
];

/// `sk://scan-progress`: a snapshot of a scan for the page.
#[derive(Debug, Clone, PartialEq, Serialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "sk://scan-progress")]
pub struct ScanProgressDto {
    /// The scan.
    pub job: JobId,
    /// What the scan is doing as a whole.
    pub state: ScanRunState,
    /// The stages of this scan, in their order.
    pub stages: Vec<ScanStageDto>,
    /// What the stage [`ScanStage::Known`] looks for: its label depends on it.
    pub known: CollectorToggles,
    /// Findings so far; `None` before the first ones.
    pub found: Option<u32>,
    /// Time since the start without the wait for the answer about the cloud.
    pub elapsed_ms: u64,
    /// The running stage has not moved for 30 seconds.
    pub slow: bool,
}

/// State of a scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScanRunState {
    /// The stages are under way.
    Running,
    /// The user is being asked about the cloud (SPEC-11 §4.12).
    WaitingCloud,
    /// All stages are over, the results are being prepared.
    Finishing,
    /// The user stopped the scan, it is about to end.
    Stopping,
    /// The scan failed. The stages stay as they were at that moment.
    Failed {
        /// Why.
        error: CmdError,
    },
}

/// A stage of a scan: one or two phases of the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScanStage {
    /// Apps, games and Windows settings.
    Known,
    /// Files of the user and unknown folders.
    Folders,
    /// Sizes of the findings.
    Sizes,
    /// AI analysis.
    Ai,
}

/// Status of a stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StageStatus {
    /// Not started.
    Pending,
    /// Under way.
    Running,
    /// Over.
    Done,
    /// Over without a result, the Journal says why.
    Skipped,
}

/// A stage of a scan and its numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ScanStageDto {
    /// The stage.
    pub stage: ScanStage,
    /// Its status.
    pub status: StageStatus,
    /// Units done; never decreases.
    pub done: Option<u64>,
    /// Units in total, if known.
    pub total: Option<u64>,
    /// The folder being processed, as a template; only while the stage is running.
    pub current: Option<String>,
}

/// Progress of one scan. Time comes from the caller, so that there is no clock inside.
#[derive(Debug)]
pub struct ScanProgress {
    stages: Vec<ScanStageDto>,
    known: CollectorToggles,
    phase: Option<ScanPhase>,
    ai_skipped: bool,
    found: Option<u32>,
    started: Instant,
    /// When the question about the cloud appeared, while it has no answer.
    asked: Option<Instant>,
    /// Answers about the cloud took this long.
    waited: Duration,
    /// [`Self::active`] at the last change of a stage, its number or its folder.
    moved: Duration,
    stopping: bool,
    failed: Option<(CmdError, Instant)>,
}

impl ScanProgress {
    /// Progress of a scan with `options` that starts at `now`.
    pub fn new(options: &ScanOptions, now: Instant) -> Self {
        let on = options.collectors;
        let stages = [
            (ScanStage::Known, on.rules || on.games || on.system),
            (ScanStage::Folders, on.heuristics),
            (ScanStage::Sizes, true),
            (ScanStage::Ai, on.heuristics && options.llm != LlmMode::Off),
        ];
        Self {
            stages: stages
                .into_iter()
                .filter(|(_, present)| *present)
                .map(|(stage, _)| ScanStageDto {
                    stage,
                    status: StageStatus::Pending,
                    done: None,
                    total: None,
                    current: None,
                })
                .collect(),
            known: on,
            phase: None,
            ai_skipped: false,
            found: None,
            started: now,
            asked: None,
            waited: Duration::ZERO,
            moved: Duration::ZERO,
            stopping: false,
            failed: None,
        }
    }

    /// Takes an event of the engine into account.
    pub fn apply(&mut self, event: &Event, now: Instant) {
        match event {
            Event::PhaseStarted { phase } => {
                self.phase = Some(*phase);
                match phase {
                    ScanPhase::Score | ScanPhase::Done => self.finish_all(),
                    _ => self.start_stage(*phase, now),
                }
            }
            Event::PhaseFinished { phase, .. } => self.finish_stage(*phase, now),
            Event::Progress {
                phase,
                done,
                total,
                current,
            } => self.count(*phase, *done, *total, current.as_ref(), now),
            Event::FindingsAdded { count } => {
                self.found = Some(self.found.unwrap_or_default().saturating_add(*count));
            }
            Event::Issue { issue } => {
                self.ai_skipped |= self.phase == Some(ScanPhase::Classify)
                    && AI_SKIPPED.contains(&issue.message_key.as_str());
            }
            Event::BackupProgress { .. }
            | Event::BackupPhaseStarted { .. }
            | Event::RestorePhaseStarted { .. }
            | Event::ProgramInstall { .. }
            | Event::Log { .. } => {}
        }
    }

    /// The question about the cloud appeared (`open`) or was answered: the clock stops for it.
    pub fn cloud_question(&mut self, open: bool, now: Instant) {
        if open {
            self.asked.get_or_insert(now);
        } else if let Some(asked) = self.asked.take() {
            self.waited += now.saturating_duration_since(asked);
        }
    }

    /// The user stopped the scan. A question about the cloud makes no sense any more.
    pub fn stop(&mut self, now: Instant) {
        self.cloud_question(false, now);
        self.stopping = true;
    }

    /// The scan failed with `error`.
    pub fn fail(&mut self, error: CmdError, now: Instant) {
        self.cloud_question(false, now);
        self.failed = Some((error, now));
    }

    /// The snapshot at `now`.
    pub fn snapshot(&self, job: JobId, now: Instant) -> ScanProgressDto {
        ScanProgressDto {
            job,
            state: self.state(),
            stages: self.stages.clone(),
            known: self.known,
            found: self.found,
            elapsed_ms: u64::try_from(self.active(now).as_millis()).unwrap_or(u64::MAX),
            slow: self.still(now).is_some_and(|still| still >= SLOW_AFTER),
        }
    }

    /// When the scan becomes slow if nothing moves until then; `None` if it already is or if
    /// no stage is running.
    pub fn slow_at(&self, now: Instant) -> Option<Instant> {
        let left = SLOW_AFTER.checked_sub(self.still(now)?)?;
        (!left.is_zero()).then(|| now + left)
    }

    /// What the scan is doing as a whole.
    pub fn state(&self) -> ScanRunState {
        if let Some((error, _)) = &self.failed {
            ScanRunState::Failed {
                error: error.clone(),
            }
        } else if self.stopping {
            ScanRunState::Stopping
        } else if self.asked.is_some() {
            ScanRunState::WaitingCloud
        } else if matches!(self.phase, Some(ScanPhase::Score | ScanPhase::Done)) {
            ScanRunState::Finishing
        } else {
            ScanRunState::Running
        }
    }

    /// Time of the scan itself: without waiting for the user, and not after a failure.
    fn active(&self, now: Instant) -> Duration {
        let now = self.failed.as_ref().map_or(now, |(_, at)| *at);
        let waiting = self
            .asked
            .map_or(Duration::ZERO, |asked| now.saturating_duration_since(asked));
        now.saturating_duration_since(self.started)
            .saturating_sub(self.waited + waiting)
    }

    /// How long nothing has moved; `None` while there is no step to wait for.
    fn still(&self, now: Instant) -> Option<Duration> {
        (self.state() == ScanRunState::Running).then(|| self.active(now).saturating_sub(self.moved))
    }

    /// The stage `phase` belongs to, if this scan has it.
    fn stage(&mut self, phase: ScanPhase) -> Option<&mut ScanStageDto> {
        let stage = match phase {
            // Belongs to the first stage, whichever it is.
            ScanPhase::Environment => return self.stages.first_mut(),
            ScanPhase::Collect => ScanStage::Known,
            ScanPhase::Heuristics => ScanStage::Folders,
            ScanPhase::Measure => ScanStage::Sizes,
            ScanPhase::Classify => ScanStage::Ai,
            ScanPhase::Score | ScanPhase::Done => return None,
        };
        self.stages.iter_mut().find(|it| it.stage == stage)
    }

    fn start_stage(&mut self, phase: ScanPhase, now: Instant) {
        if let Some(stage) = self.stage(phase) {
            if stage.status == StageStatus::Pending {
                stage.status = StageStatus::Running;
                self.moved = self.active(now);
            }
        }
    }

    fn finish_stage(&mut self, phase: ScanPhase, now: Instant) {
        // The first stage goes on after the environment.
        if phase == ScanPhase::Environment {
            return;
        }
        let status = if phase == ScanPhase::Classify && self.ai_skipped {
            StageStatus::Skipped
        } else {
            StageStatus::Done
        };
        if let Some(stage) = self.stage(phase) {
            stage.status = status;
            stage.current = None;
            self.moved = self.active(now);
        }
    }

    fn finish_all(&mut self) {
        for stage in &mut self.stages {
            if stage.status != StageStatus::Skipped {
                stage.status = StageStatus::Done;
            }
            stage.current = None;
        }
    }

    fn count(
        &mut self,
        phase: ScanPhase,
        done: u64,
        total: Option<u64>,
        current: Option<&String>,
        now: Instant,
    ) {
        // The numbers of `Collect` are rules, not files: they are not shown.
        if matches!(phase, ScanPhase::Environment | ScanPhase::Collect) {
            return;
        }
        let Some(stage) = self.stage(phase) else {
            return;
        };
        if stage.status != StageStatus::Running {
            return;
        }
        let new = ScanStageDto {
            done: stage.done.max(Some(done)),
            total,
            current: current.cloned(),
            ..*stage
        };
        if *stage != new {
            *stage = new;
            self.moved = self.active(now);
        }
    }
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
