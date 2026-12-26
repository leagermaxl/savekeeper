//! Time limits in tests on a busy computer.

use std::time::Duration;

/// Attempts before a limit counts as broken.
const ATTEMPTS: usize = 5;

/// After a slow attempt, so that all of them do not fall into the same busy moment.
const PAUSE: Duration = Duration::from_secs(2);

/// Repeats `attempt`, which returns the time it took, until it takes less than `limit`.
/// Other programs can delay an attempt, but code that is really too slow never passes.
/// Slow attempts are printed.
pub async fn in_time(limit: Duration, mut attempt: impl AsyncFnMut() -> Duration) {
    let mut took = Vec::new();
    while took.len() < ATTEMPTS {
        let elapsed = attempt().await;
        if elapsed < limit {
            return;
        }
        took.push(elapsed);
        eprintln!("attempt {}: {elapsed:?}, limit {limit:?}", took.len());
        tokio::time::sleep(PAUSE).await;
    }
    panic!("never within {limit:?}: {took:?}");
}
