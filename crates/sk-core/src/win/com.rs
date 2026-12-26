//! COM on the current thread, for calls of the Windows shell.

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

/// Keeps COM ready on this thread until dropped.
pub(super) struct Com(());

impl Com {
    /// `None` if the thread uses COM in another mode: the shell then does without.
    pub(super) fn start() -> Option<Self> {
        // SAFETY: no reserved argument; `drop` balances a successful call.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .is_ok()
            .then_some(Self(()))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: balances the successful `CoInitializeEx` of `start`. `Com` is dropped on
        // the same thread: both users keep it in a local variable.
        unsafe { CoUninitialize() };
    }
}
