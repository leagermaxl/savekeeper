//! Phases of a whole backup as the window gets them (SPEC-10 §4.3, T-10-15).

use sk_backup::BackupStatus;
use sk_core::events::{BackupPhase, Event};
use sk_core::CancellationToken;
use tokio::sync::mpsc::unbounded_channel;

use super::ids;
use super::pc::*;

/// The phases in `events`.
pub(super) fn phases(events: &[Event]) -> Vec<BackupPhase> {
    let phase = |event: &Event| match event {
        Event::BackupPhaseStarted { phase } => Some(*phase),
        _ => None,
    };
    events.iter().filter_map(phase).collect()
}

/// `Finish` promises that there will be a backup.
#[tokio::test]
async fn cancellation_after_finish_comes_too_late() {
    let pc = Pc::new();
    pc.write(r"{APPDATA}\App\a.txt", b"content");
    let findings = [pc.set(r"{APPDATA}\App")];
    for format in FORMATS {
        let cancel = CancellationToken::new();
        let (tx, mut rx) = unbounded_channel();
        let job = pc.job().with_format(format);
        let (report, target) = (pc.report(&findings), pc.backup_target());
        let run = job.run(report, ids(&findings), target, tx, cancel.clone());
        let window = async {
            let mut finished = false;
            while let Some(event) = rx.recv().await {
                let phase = BackupPhase::Finish;
                if event == (Event::BackupPhaseStarted { phase }) {
                    finished = true;
                    cancel.cancel();
                }
            }
            finished
        };
        let (result, finished) = tokio::join!(run, window);
        assert!(finished);
        let result = result.unwrap();
        assert_eq!(result.status, BackupStatus::Complete);
        let manifest = manifest(&contents(&result.output_path));
        assert_eq!(manifest.status, BackupStatus::Complete);
    }
    assert_eq!(pc.in_target(), ["backup", "backup.zip"]);
}
