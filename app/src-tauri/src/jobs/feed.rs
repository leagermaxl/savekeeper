//! How often snapshots of a scan go to the page (SPEC-11 §4.2).

use std::time::{Duration, Instant};

use crate::progress::ScanProgressDto;

/// Between two snapshots that differ only in numbers and folders.
const INTERVAL: Duration = Duration::from_millis(100);

/// The last snapshot that was sent.
#[derive(Debug, Default)]
pub(super) struct Feed {
    sent: Option<(ScanProgressDto, Instant)>,
}

impl Feed {
    /// When to send `new`: a change of the state or of a stage at once, other changes at most
    /// every [`INTERVAL`]. `None` if only the time went on, which the page counts by itself.
    pub(super) fn due(&self, new: &ScanProgressDto, now: Instant) -> Option<Instant> {
        let Some((sent, at)) = &self.sent else {
            return Some(now);
        };
        let steps = |it: &ScanProgressDto| -> Vec<_> {
            it.stages.iter().map(|stage| stage.status).collect()
        };
        if new.state != sent.state || new.slow != sent.slow || steps(new) != steps(sent) {
            Some(now)
        } else if new.found != sent.found || new.stages != sent.stages {
            Some(*at + INTERVAL)
        } else {
            None
        }
    }

    /// `snapshot` was sent.
    pub(super) fn sent(&mut self, snapshot: ScanProgressDto, now: Instant) {
        self.sent = Some((snapshot, now));
    }
}

#[cfg(test)]
mod tests {
    use sk_core::events::{Event, ScanPhase};
    use sk_engine::ScanOptions;

    use super::*;
    use crate::jobs::JobId;
    use crate::progress::ScanProgress;

    #[test]
    fn numbers_wait_stages_do_not() {
        let start = Instant::now();
        let ms = |ms| start + Duration::from_millis(ms);
        let mut feed = Feed::default();
        let mut scan = ScanProgress::new(&ScanOptions::default(), start);
        let at = |scan: &ScanProgress, now| scan.snapshot(JobId::nil(), now);

        assert_eq!(feed.due(&at(&scan, start), start), Some(start));
        feed.sent(at(&scan, start), start);
        assert_eq!(feed.due(&at(&scan, ms(500)), ms(500)), None, "only time");

        let phase = ScanPhase::Measure;
        scan.apply(&Event::PhaseStarted { phase }, ms(500));
        assert_eq!(feed.due(&at(&scan, ms(500)), ms(500)), Some(ms(500)));
        feed.sent(at(&scan, ms(500)), ms(500));

        scan.apply(&Event::FindingsAdded { count: 1 }, ms(510));
        assert_eq!(feed.due(&at(&scan, ms(510)), ms(510)), Some(ms(600)));
        let progress = Event::Progress {
            phase,
            done: 1,
            total: Some(2),
            current: None,
        };
        scan.apply(&progress, ms(520));
        assert_eq!(feed.due(&at(&scan, ms(520)), ms(520)), Some(ms(600)));
        // The interval does not hold back the state.
        scan.stop(ms(530));
        assert_eq!(feed.due(&at(&scan, ms(530)), ms(530)), Some(ms(530)));
        feed.sent(at(&scan, ms(530)), ms(530));
        assert_eq!(feed.due(&at(&scan, ms(900)), ms(900)), None);
    }

    #[test]
    fn becoming_slow_is_sent_at_once() {
        let start = Instant::now();
        let mut feed = Feed::default();
        let scan = ScanProgress::new(&ScanOptions::default(), start);
        feed.sent(scan.snapshot(JobId::nil(), start), start);
        let later = scan.slow_at(start).unwrap();
        assert_eq!(
            feed.due(&scan.snapshot(JobId::nil(), later), later),
            Some(later)
        );
    }
}
