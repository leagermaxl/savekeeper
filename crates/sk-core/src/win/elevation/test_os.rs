//! Windows API needed only by tests: a file call that waits for ever, a handle of another
//! process.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::time::Duration;

use windows::Win32::Foundation::{
    DuplicateHandle, DUPLICATE_SAME_ACCESS, ERROR_IO_PENDING, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
use windows::Win32::System::Ioctl::FSCTL_REQUEST_BATCH_OPLOCK;
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};

/// A second handle, owned by this process, for what `value` is in `process`. It keeps the
/// object when that process ends.
pub(super) fn copy_handle(process: &impl AsRawHandle, value: usize) -> io::Result<OwnedHandle> {
    let mut copy = HANDLE::default();
    // SAFETY: the process handle is open, the pseudo handle of this process is always
    // valid and `copy` is writable. A wrong `value` is only an error.
    unsafe {
        DuplicateHandle(
            HANDLE(process.as_raw_handle()),
            HANDLE(value as *mut _),
            GetCurrentProcess(),
            &mut copy,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        )
    }?;
    // SAFETY: `copy` was just created and has no other owner.
    Ok(unsafe { OwnedHandle::from_raw_handle(copy.0) })
}

/// A batch oplock whose break is never acknowledged: until this is dropped, every other
/// attempt to open the file waits.
pub(super) struct Oplock {
    file: File,
    overlapped: Box<OVERLAPPED>,
    event: OwnedHandle,
}

// SAFETY: the pointers in OVERLAPPED refer to nothing of the thread; the handles may be
// used from any thread.
unsafe impl Send for Oplock {}

impl Oplock {
    /// Creates the file if needed. Nobody else may have it open.
    pub(super) fn take(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(FILE_FLAG_OVERLAPPED.0)
            .open(path)?;
        // SAFETY: no attributes, no name; a manual-reset event that is not signalled.
        let event = unsafe { CreateEventW(None, true, false, None) }?;
        // SAFETY: `event` was just created and has no other owner.
        let event = unsafe { OwnedHandle::from_raw_handle(event.0) };
        let mut overlapped = Box::new(OVERLAPPED {
            hEvent: HANDLE(event.as_raw_handle()),
            ..Default::default()
        });
        // SAFETY: the handle is open for overlapped calls; `overlapped` is on the heap and
        // lives until the request has ended (see `Drop`).
        let result = unsafe {
            DeviceIoControl(
                HANDLE(file.as_raw_handle()),
                FSCTL_REQUEST_BATCH_OPLOCK,
                None,
                0,
                None,
                0,
                None,
                Some(&mut *overlapped),
            )
        };
        match result {
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => Ok(Self {
                file,
                overlapped,
                event,
            }),
            Err(e) => Err(e.into()),
            Ok(()) => Err(io::Error::other("the oplock ended at once")),
        }
    }

    /// Whether somebody tries to open the file within `limit`, and so is stuck.
    pub(super) fn is_waited_for(&self, limit: Duration) -> bool {
        // SAFETY: the event handle is open.
        let wait = unsafe {
            WaitForSingleObject(HANDLE(self.event.as_raw_handle()), limit.as_millis() as u32)
        };
        wait == WAIT_OBJECT_0
    }
}

impl Drop for Oplock {
    fn drop(&mut self) {
        let handle = HANDLE(self.file.as_raw_handle());
        let mut bytes = 0;
        // SAFETY: the handle and `overlapped` belong to the request; after the second call
        // the request has ended and the system does not use `overlapped` any more.
        unsafe {
            let _ = CancelIoEx(handle, Some(&*self.overlapped));
            let _ = GetOverlappedResult(handle, &*self.overlapped, &mut bytes, true);
        }
        // Closing the file lets the others go on.
    }
}
