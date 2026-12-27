//! File attributes without opening the file (SPEC-02 §3.5, §3.7).
//!
//! `GetFileAttributesW` only reads the directory entry, so a cloud-only file
//! is not recalled. Outside Windows there are no such attributes: the stub
//! checks that the entry exists and returns 0.
//!
//! `SetFileAttributesW` is used only on files the backup wrote itself
//! (SPEC-10 §4.3) and in tests, and `MoveFileExW` only on the finished backup
//! (SPEC-10 FR-10-07) and by a restore (SPEC-13 §4.3), whose rollback is the only one to delete; a scan and a backup never change
//! user files (principle P1).

use std::io;
use std::path::Path;

/// Raw `FILE_ATTRIBUTE_*` flags of the entry at `path` itself (a link is not
/// followed); the file is not opened. A missing entry is
/// [`io::ErrorKind::NotFound`], other failures are the OS error as is.
#[cfg(windows)]
pub(crate) fn attributes(path: &Path) -> io::Result<u32> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::GetLastError;
    use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};

    let name = super::wide(crate::path::to_extended(path));
    // SAFETY: `name` is NUL-terminated and outlives the call.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(name.as_ptr())) };
    if attrs == INVALID_FILE_ATTRIBUTES {
        // SAFETY: no arguments; reads the error of the call just above.
        let code = unsafe { GetLastError() };
        // Win32 error codes fit in an `i32`, as `std` itself assumes.
        return Err(io::Error::from_raw_os_error(code.0 as i32));
    }
    Ok(attrs)
}

/// Stub for other OSes: 0 for an existing entry (a link is not followed).
#[cfg(not(windows))]
pub(crate) fn attributes(path: &Path) -> io::Result<u32> {
    std::fs::symlink_metadata(path).map(|_| 0)
}

/// Sets the `FILE_ATTRIBUTE_*` flags of the entry at `path` (`SetFileAttributesW`
/// on the extended path); 0 means `FILE_ATTRIBUTE_NORMAL`.
#[cfg(windows)]
pub(crate) fn set_attributes(path: &Path, attrs: u32) -> io::Result<()> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        SetFileAttributesW, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES,
    };

    let attrs = if attrs == 0 {
        FILE_ATTRIBUTE_NORMAL
    } else {
        FILE_FLAGS_AND_ATTRIBUTES(attrs)
    };
    let name = super::wide(crate::path::to_extended(path));
    // SAFETY: `name` is NUL-terminated and outlives the call.
    unsafe { SetFileAttributesW(PCWSTR(name.as_ptr()), attrs) }.map_err(win32_error)
}

/// The OS error of a failed call; `HRESULT_FROM_WIN32` gives back the Win32 code,
/// so that `kind()` works.
#[cfg(windows)]
fn win32_error(e: windows::core::Error) -> io::Error {
    let hr = e.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
    } else {
        io::Error::from(e)
    }
}

/// Renames a file or a folder within a volume (`MoveFileExW` on extended paths,
/// without `MOVEFILE_REPLACE_EXISTING` and `MOVEFILE_COPY_ALLOWED`).
#[cfg(windows)]
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};

    let from = super::wide(crate::path::to_extended(from));
    let to = super::wide(crate::path::to_extended(to));
    // SAFETY: both names are NUL-terminated and outlive the call.
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(win32_error)
}

/// Stub for other OSes: `std` has no rename that refuses an existing target, so the
/// check and the rename are two steps.
#[cfg(not(windows))]
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to)
}

/// Marks the open file or empty folder for deletion. `FILE_DISPOSITION_FLAG_POSIX_SEMANTICS`
/// frees the name as soon as `file` is closed, also if another program still reads the file;
/// file systems without it get the plain deletion.
#[cfg(windows)]
pub(crate) fn remove_open(file: &std::fs::File, _: &Path) -> io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FileDispositionInfo, FileDispositionInfoEx, SetFileInformationByHandle,
        FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO,
        FILE_DISPOSITION_INFO_EX, FILE_DISPOSITION_INFO_EX_FLAGS,
    };

    let handle = HANDLE(file.as_raw_handle());
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
            FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0,
        ),
    };
    // SAFETY: `handle` is open while `file` is borrowed; `info` has the type of this class and
    // outlives the call.
    let removed = unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfoEx,
            std::ptr::from_ref(&info).cast::<c_void>(),
            size_of_val(&info) as u32,
        )
    };
    if removed.is_ok() {
        return Ok(());
    }
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: as above.
    unsafe {
        SetFileInformationByHandle(
            handle,
            FileDispositionInfo,
            std::ptr::from_ref(&info).cast::<c_void>(),
            size_of_val(&info) as u32,
        )
    }
    .map_err(win32_error)
}

/// Stub for other OSes: there is no deletion by handle.
#[cfg(not(windows))]
pub(crate) fn remove_open(file: &std::fs::File, path: &Path) -> io::Result<()> {
    if file.metadata()?.is_dir() {
        std::fs::remove_dir(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// Stub for other OSes: only `FILE_ATTRIBUTE_READONLY` (0x1) has a counterpart,
/// the read-only permission; the other flags are ignored.
#[cfg(not(windows))]
pub(crate) fn set_attributes(path: &Path, attrs: u32) -> io::Result<()> {
    let mut perms = std::fs::symlink_metadata(path)?.permissions();
    let readonly = attrs & 0x1 != 0;
    if perms.readonly() != readonly {
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(readonly);
        std::fs::set_permissions(path, perms)?;
    }
    Ok(())
}
