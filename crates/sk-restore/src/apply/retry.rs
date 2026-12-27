//! Another attempt when a file is locked (SPEC-13 §5, as SPEC-10 FR-10-05).

use std::io::{self, ErrorKind};
use std::time::Duration;

use sk_backup::RetryPolicy;
use sk_core::CancellationToken;

use super::report::RestoreErrorCode;

/// The cancellation is checked at least this often.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// Whether another program holds the file: `ERROR_SHARING_VIOLATION`, `ERROR_LOCK_VIOLATION`.
pub(super) fn is_locked(e: &io::Error) -> bool {
    cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33))
}

/// Runs `op` again while `is_temporary` says so. Without `cancel` it cannot be stopped.
/// `None` if it was cancelled.
pub(super) fn retry<T>(
    policy: &RetryPolicy,
    cancel: Option<&CancellationToken>,
    is_temporary: fn(&io::Error) -> bool,
    mut op: impl FnMut() -> io::Result<T>,
) -> Option<io::Result<T>> {
    let mut attempt = 0;
    loop {
        match op() {
            Err(e) if attempt < policy.attempts && is_temporary(&e) => {
                let index = usize::try_from(attempt).unwrap_or(usize::MAX);
                let delays = &policy.delays_ms;
                let delay = delays.get(index).or(delays.last()).copied();
                if !wait(Duration::from_millis(delay.unwrap_or(0)), cancel) {
                    return None;
                }
                attempt += 1;
            }
            result => return Some(result),
        }
    }
}

/// `false` if it was cancelled.
fn wait(mut left: Duration, cancel: Option<&CancellationToken>) -> bool {
    loop {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return false;
        }
        if left.is_zero() {
            return true;
        }
        let step = left.min(CANCEL_POLL);
        std::thread::sleep(step);
        left -= step;
    }
}

/// Code of an error at the place of a file.
pub(super) fn code_of(e: &io::Error) -> RestoreErrorCode {
    /// `ERROR_INVALID_NAME`, `ERROR_FILENAME_EXCED_RANGE`.
    const BAD_NAME: [i32; 2] = [123, 206];
    let is_bad_name = cfg!(windows)
        && e.raw_os_error()
            .is_some_and(|code| BAD_NAME.contains(&code));
    match e.kind() {
        _ if is_locked(e) => RestoreErrorCode::Locked,
        _ if is_bad_name => RestoreErrorCode::InvalidPath,
        ErrorKind::PermissionDenied => RestoreErrorCode::AccessDenied,
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => RestoreErrorCode::InsufficientSpace,
        ErrorKind::InvalidFilename => RestoreErrorCode::InvalidPath,
        _ => RestoreErrorCode::Io,
    }
}
