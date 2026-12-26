//! Keeps the computer awake during a scan (SPEC-01 §4.4, SPEC-02 §3.9),
//! except while the scan waits for the user.

use std::future::Future;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use sk_core::win::power::KeepAwake;

/// Keeps the computer awake until the result is dropped; replaced in tests,
/// because the real state is shared by the whole machine.
pub(super) type Request = Arc<dyn Fn() -> io::Result<Box<dyn Send>> + Send + Sync>;

/// The real [`Request`]. Everybody can see the reason (`powercfg /requests`).
pub(super) fn system() -> Request {
    Arc::new(|| {
        let request = KeepAwake::new("SaveKeeper is scanning")?;
        Ok(Box::new(request))
    })
}

/// The request of one run; dropped with it, however the run ends.
pub(super) struct Awake {
    /// `None`: this run lets the computer sleep.
    request: Option<Request>,
    held: Mutex<Option<Box<dyn Send>>>,
}

impl Awake {
    /// Keeps the computer awake from now on. A failed request is only logged.
    pub(super) fn new(request: &Request) -> Self {
        let awake = Self {
            request: Some(Arc::clone(request)),
            held: Mutex::new(None),
        };
        awake.take();
        awake
    }

    /// Never keeps the computer awake.
    pub(super) fn off() -> Self {
        Self {
            request: None,
            held: Mutex::new(None),
        }
    }

    /// Lets the computer sleep while `wait` runs. If this future is dropped
    /// before the end, the request is not made again.
    pub(super) async fn paused<T>(&self, wait: impl Future<Output = T>) -> T {
        self.set(None);
        let out = wait.await;
        self.take();
        out
    }

    fn take(&self) {
        let Some(request) = &self.request else {
            return;
        };
        match request() {
            Ok(held) => self.set(Some(held)),
            Err(error) => {
                tracing::warn!(%error, "the computer may go to sleep during the scan");
            }
        }
    }

    fn set(&self, held: Option<Box<dyn Send>>) {
        *self.held.lock().unwrap_or_else(PoisonError::into_inner) = held;
    }
}

#[cfg(test)]
#[path = "awake_tests.rs"]
mod tests;
