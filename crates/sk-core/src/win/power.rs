//! Keeps the computer awake during a long operation (SPEC-02 §3.9).
//!
//! The request belongs to a kernel handle, not to a thread, so unlike
//! `SetThreadExecutionState` it suits tasks that move between threads. Windows drops it
//! when the process ends. The display may still turn off; an explicit sleep and closing
//! the lid are not blocked. Outside Windows this is a stub.

#[cfg(windows)]
use windows::core::PWSTR;
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};

/// While it lives, the system does not go to sleep on its own.
#[must_use = "the computer may sleep again as soon as this is dropped"]
#[derive(Debug)]
pub struct KeepAwake {
    #[cfg(windows)]
    handle: HANDLE,
}

#[cfg(windows)]
impl KeepAwake {
    /// Creates and sets the request. `reason` is shown to the user by
    /// `powercfg /requests`, so it must not contain personal data.
    pub fn new(reason: &str) -> std::io::Result<Self> {
        // POWER_REQUEST_CONTEXT_VERSION.
        const VERSION: u32 = 0;

        let mut reason = super::wide(reason);
        let context = REASON_CONTEXT {
            Version: VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(reason.as_mut_ptr()),
            },
        };
        // SAFETY: `context` and the NUL-terminated `reason` it points to outlive the call,
        // which copies the string; the flag matches the union field that is set.
        let handle = unsafe { PowerCreateRequest(&context) }?;
        // From here on the handle is closed on every path.
        let request = Self { handle };
        // SAFETY: `handle` is an open power request.
        unsafe { PowerSetRequest(request.handle, PowerRequestSystemRequired) }?;
        Ok(request)
    }
}

#[cfg(not(windows))]
impl KeepAwake {
    /// Stub outside Windows: does nothing.
    pub fn new(_reason: &str) -> std::io::Result<Self> {
        Ok(Self {})
    }
}

#[cfg(windows)]
impl KeepAwake {
    /// Lets the system sleep again; an error if the request is not set.
    fn clear(&self) -> windows::core::Result<()> {
        // SAFETY: `handle` is an open power request owned by `self`.
        unsafe { PowerClearRequest(self.handle, PowerRequestSystemRequired) }
    }
}

#[cfg(windows)]
impl Drop for KeepAwake {
    fn drop(&mut self) {
        // Fails only if `new` could not set the request.
        let _ = self.clear();
        // SAFETY: `handle` came from `PowerCreateRequest` and is closed only here.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

// SAFETY: a power request is not tied to the thread that created it; its handle may be
// used and closed from any thread.
#[cfg(windows)]
unsafe impl Send for KeepAwake {}
// SAFETY: `&KeepAwake` exposes no operations on the handle.
#[cfg(windows)]
unsafe impl Sync for KeepAwake {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_between_threads() {
        fn check<T: Send + Sync>(_: &T) {}
        let request = KeepAwake::new("SaveKeeper test").unwrap();
        check(&request);
        std::thread::spawn(move || drop(request)).join().unwrap();
    }

    #[cfg(windows)]
    mod windows_only {
        use windows::Win32::System::Power::{
            CallNtPowerInformation, SystemExecutionState, ES_SYSTEM_REQUIRED,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};

        use super::*;

        /// Whether something in the system keeps it awake now.
        fn system_required() -> bool {
            let mut state = 0u32;
            // SAFETY: no input; the output is a writable ULONG of the passed size.
            let status = unsafe {
                CallNtPowerInformation(
                    SystemExecutionState,
                    None,
                    0,
                    Some((&raw mut state).cast()),
                    size_of::<u32>() as u32,
                )
            };
            assert!(status.is_ok(), "{status:?}");
            state & ES_SYSTEM_REQUIRED.0 != 0
        }

        #[test]
        fn request_is_set_by_new_and_cleared_once() {
            let request = KeepAwake::new("SaveKeeper test").unwrap();
            assert!(system_required());
            // Set by `new`: it can be cleared exactly once.
            request.clear().unwrap();
            assert!(request.clear().is_err());
            // Dropping a request that is already clear is harmless.
            drop(request);
        }

        #[test]
        fn handles_are_closed() {
            const ROUNDS: u32 = 5000;
            let count = || {
                let mut count = 0u32;
                // SAFETY: the pseudo handle needs no closing; `count` is writable.
                unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) }.unwrap();
                count
            };
            let before = count();
            for _ in 0..ROUNDS {
                drop(KeepAwake::new("SaveKeeper test").unwrap());
            }
            // Other tests of this process open handles too, but not thousands.
            assert!(count() < before + ROUNDS / 2);
        }
    }
}
