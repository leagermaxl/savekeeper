//! Windows API of the elevation helper: the caller and its rights, handles of folders,
//! security descriptors, the UAC prompt.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr;

use windows::core::{Error, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    LocalFree, ERROR_CANCELLED, GENERIC_WRITE, HANDLE, HLOCAL, WAIT_OBJECT_0,
};
use windows::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::Security::{
    GetTokenInformation, ImpersonateLoggedOnUser, RevertToSelf, TokenElevationType,
    TokenElevationTypeDefault, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_ACCESS_MASK,
    TOKEN_DUPLICATE, TOKEN_ELEVATION_TYPE, TOKEN_IMPERSONATE, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, GetFileType, GetFinalPathNameByHandleW, CREATE_NEW,
    FILE_ATTRIBUTE_NORMAL, FILE_NAME_NORMALIZED, FILE_SHARE_NONE, FILE_TYPE_DISK,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId};
use windows::Win32::System::SystemInformation::{GetSystemDirectoryW, GetSystemWindowsDirectoryW};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, GetProcessId, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

use crate::env::KnownFolder;
use crate::win::process::oem_code_page;
use crate::win::{from_wide, known_folders, system, wide};

fn raw(handle: &impl AsRawHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// The Win32 code of a failed call as an [`io::Error`] with the right `kind()`.
fn to_io(err: Error) -> io::Error {
    let hr = err.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
    } else {
        io::Error::from(err)
    }
}

/// A process on whose behalf a task runs, with the token of its user.
#[derive(Debug)]
pub(super) struct Caller {
    pid: u32,
    process: OwnedHandle,
    token: OwnedHandle,
}

impl Caller {
    /// Opens a process. The handle keeps the process id from being reused.
    pub(super) fn open(pid: u32) -> io::Result<Self> {
        // SAFETY: plain call; the new handle is owned right below.
        let process = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )
        }
        .map_err(to_io)?;
        // SAFETY: `process` was just opened and has no other owner.
        let process = unsafe { OwnedHandle::from_raw_handle(process.0) };
        let token = open_token(&process, TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_IMPERSONATE)?;
        Ok(Self {
            pid,
            process,
            token,
        })
    }

    /// This process.
    pub(super) fn current() -> io::Result<Self> {
        Self::open(std::process::id())
    }

    /// This process with a token that does not allow impersonation, for tests.
    #[cfg(test)]
    pub(super) fn without_impersonation() -> io::Result<Self> {
        let mut caller = Self::current()?;
        caller.token = open_token(&caller.process, TOKEN_QUERY)?;
        Ok(caller)
    }

    /// The process handle, for fake helpers in tests.
    #[cfg(test)]
    pub(super) fn into_process(self) -> OwnedHandle {
        self.process
    }

    pub(super) fn pid(&self) -> u32 {
        self.pid
    }

    pub(super) fn is_alive(&self) -> bool {
        exit_code(&self.process).is_ok_and(|code| code.is_none())
    }

    /// Path of the exe of the process.
    pub(super) fn image(&self) -> io::Result<PathBuf> {
        let mut buf = vec![0u16; 32_768];
        let mut len = buf.len() as u32;
        // SAFETY: the handle is open; `buf` holds `len` writable characters.
        unsafe {
            QueryFullProcessImageNameW(
                raw(&self.process),
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
        }
        .map_err(to_io)?;
        Ok(PathBuf::from(from_wide(&buf)))
    }

    /// `%LOCALAPPDATA%` of the user of the process.
    pub(super) fn local_app_data(&self) -> Option<PathBuf> {
        known_folders::path_for(KnownFolder::LocalAppData, Some(self.token.as_handle()))
    }

    /// Runs `f` with the rights of the process: files opened in it are checked against
    /// its user and integrity level, not against the administrator.
    ///
    /// `f` must do its work on this thread.
    pub(super) fn run_as<T>(&self, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        struct Revert;
        impl Drop for Revert {
            fn drop(&mut self) {
                // SAFETY: no arguments; ends the impersonation started below.
                if unsafe { RevertToSelf() }.is_err() {
                    // The thread would go on with a wrong identity.
                    std::process::abort();
                }
            }
        }
        // SAFETY: the token is open with TOKEN_QUERY and TOKEN_DUPLICATE.
        unsafe { ImpersonateLoggedOnUser(raw(&self.token)) }.map_err(to_io)?;
        let _revert = Revert;
        f()
    }
}

/// Whether this thread runs with the token of somebody else.
#[cfg(test)]
pub(super) fn is_impersonating() -> bool {
    use windows::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

    let mut token = HANDLE::default();
    // SAFETY: the pseudo handle of the thread is always valid; `token` is writable.
    let opened = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &mut token) };
    if opened.is_ok() {
        // SAFETY: `token` was just opened and has no other owner.
        drop(unsafe { OwnedHandle::from_raw_handle(token.0) });
    }
    opened.is_ok()
}

fn open_token(process: &OwnedHandle, access: TOKEN_ACCESS_MASK) -> io::Result<OwnedHandle> {
    let mut token = HANDLE::default();
    // SAFETY: the process handle is open; `token` is writable.
    unsafe { OpenProcessToken(raw(process), access, &mut token) }.map_err(to_io)?;
    // SAFETY: `token` was just opened and has no other owner.
    Ok(unsafe { OwnedHandle::from_raw_handle(token.0) })
}

/// Whether this process has administrator rights.
pub(super) fn is_elevated() -> bool {
    system::token_info().0
}

/// Whether UAC would ask this user for the password of another account: the token has no
/// elevated twin. The helper would then run as a stranger who has no access to the task.
pub(super) fn needs_other_account(caller: &Caller) -> bool {
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut len = 0u32;
    // SAFETY: `kind` is a TOKEN_ELEVATION_TYPE buffer of the passed size.
    let ok = unsafe {
        GetTokenInformation(
            raw(&caller.token),
            TokenElevationType,
            Some(ptr::from_mut(&mut kind).cast()),
            size_of::<TOKEN_ELEVATION_TYPE>() as u32,
            &mut len,
        )
    };
    ok.is_ok() && kind == TokenElevationTypeDefault && !is_elevated()
}

/// Exit code of a process, `None` while it runs.
pub(super) fn exit_code(process: &OwnedHandle) -> io::Result<Option<i32>> {
    // SAFETY: the handle is open; a zero timeout only asks for the state.
    if unsafe { WaitForSingleObject(raw(process), 0) } != WAIT_OBJECT_0 {
        return Ok(None);
    }
    let mut code = 0u32;
    // SAFETY: the handle is open; `code` is writable.
    unsafe { GetExitCodeProcess(raw(process), &mut code) }.map_err(to_io)?;
    Ok(Some(code as i32))
}

/// Process id, 0 when it is not available.
pub(super) fn process_id(process: &OwnedHandle) -> u32 {
    // SAFETY: the handle is open.
    unsafe { GetProcessId(raw(process)) }
}

/// The process that created the pipe a client is connected to.
pub(super) fn pipe_server(pipe: &impl AsRawHandle) -> io::Result<u32> {
    let mut pid = 0u32;
    // SAFETY: the pipe handle is open; `pid` is writable.
    unsafe { GetNamedPipeServerProcessId(raw(pipe), &mut pid) }.map_err(to_io)?;
    Ok(pid)
}

/// The process connected to a pipe of this process.
pub(super) fn pipe_client(pipe: &impl AsRawHandle) -> io::Result<u32> {
    let mut pid = 0u32;
    // SAFETY: the pipe handle is open; `pid` is writable.
    unsafe { GetNamedPipeClientProcessId(raw(pipe), &mut pid) }.map_err(to_io)?;
    Ok(pid)
}

/// Whether an open file is on a disk, not a pipe or a device.
pub(super) fn is_disk_file(file: &File) -> bool {
    // SAFETY: the handle is open.
    unsafe { GetFileType(raw(file)) == FILE_TYPE_DISK }
}

/// Ends this process at once: no destructors, no waiting for other threads. Waiting file
/// calls are cancelled by the system.
pub(super) fn end_process(code: u8) {
    // SAFETY: the pseudo handle of the current process is always valid.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), u32::from(code)) };
}

/// The real path of an open file or folder, with links and substituted drives resolved
/// and without `\\?\`. A network path keeps its `\\?\UNC\` form.
pub(super) fn final_path(file: &File) -> io::Result<PathBuf> {
    let mut buf = vec![0u16; 32_768];
    // SAFETY: the handle is open and `buf` is a writable slice.
    let len = unsafe { GetFinalPathNameByHandleW(raw(file), &mut buf, FILE_NAME_NORMALIZED) };
    if len == 0 {
        return Err(io::Error::last_os_error());
    }
    if len as usize >= buf.len() {
        return Err(io::ErrorKind::InvalidFilename.into());
    }
    let path = from_wide(&buf);
    Ok(match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => PathBuf::from(plain),
        _ => PathBuf::from(path),
    })
}

/// `{WINDIR}\System32` from the system, not from the environment: a user can set `windir`
/// for elevated processes in `HKCU\Environment`.
pub(super) fn system_dir() -> io::Result<PathBuf> {
    let mut buf = [0u16; 261];
    // SAFETY: `buf` is a writable slice; the result is its used length.
    let len = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(from_wide(&buf)))
}

/// The Windows folder of the system, not from the environment (see [`system_dir`]).
pub(super) fn windows_dir() -> io::Result<PathBuf> {
    let mut buf = [0u16; 261];
    // SAFETY: `buf` is a writable slice; the result is its used length.
    let len = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
    if len == 0 || len >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(from_wide(&buf)))
}

/// Random bytes for keys.
pub(super) fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0u8; N];
    // SAFETY: `bytes` is a writable slice; no algorithm handle with this flag.
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(to_io)?;
    Ok(bytes)
}

/// Text of a console program (OEM code page of the system); invalid bytes become U+FFFD or `?`.
pub(super) fn decode_oem(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let code_page = oem_code_page().unwrap_or(CP_OEMCP);
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0);
    // SAFETY: without an output buffer the call returns the needed length.
    let len = unsafe { MultiByteToWideChar(code_page, flags, bytes, None) };
    let mut buf = vec![0u16; usize::try_from(len).unwrap_or(0)];
    // SAFETY: `buf` is a writable slice.
    let len = unsafe { MultiByteToWideChar(code_page, flags, bytes, Some(&mut buf)) };
    String::from_utf16_lossy(&buf[..usize::try_from(len).unwrap_or(0).min(buf.len())])
}

/// A security descriptor for new objects, from its SDDL text.
pub(super) struct Security {
    descriptor: PSECURITY_DESCRIPTOR,
}

impl Security {
    /// Full access for the current user, and with `administrators` also for that group;
    /// nobody else, nothing inherited.
    pub(super) fn private(administrators: bool) -> io::Result<Self> {
        let sid = system::token_info()
            .1
            .ok_or_else(|| io::Error::other("the SID of the user is not available"))?;
        let group = if administrators { "(A;;GA;;;BA)" } else { "" };
        Self::from_sddl(&format!("D:P(A;;GA;;;{sid}){group}"))
    }

    fn from_sddl(sddl: &str) -> io::Result<Self> {
        let sddl = wide(sddl);
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `sddl` is NUL-terminated; `descriptor` receives a LocalAlloc'ed buffer.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(to_io)?;
        Ok(Self { descriptor })
    }

    /// Attributes for a create call; valid while `self` lives. Handles are not inherited.
    pub(super) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.descriptor.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for Security {
    fn drop(&mut self) {
        // SAFETY: the buffer was allocated with LocalAlloc and is not used afterwards.
        let _ = unsafe { LocalFree(Some(HLOCAL(self.descriptor.0))) };
    }
}

/// Creates a file that only the current user can open; fails if it exists.
pub(super) fn create_private_file(path: &Path) -> io::Result<File> {
    let security = Security::private(false)?;
    let attributes = security.attributes();
    let name = wide(crate::path::to_extended(path));
    // SAFETY: `name` is NUL-terminated; `attributes` and its descriptor outlive the call.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            Some(&attributes),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(to_io)?;
    // SAFETY: `handle` was just opened and has no other owner.
    Ok(unsafe { File::from_raw_handle(handle.0) })
}

/// Creates a folder with the security descriptor `sddl` in one step; fails if it exists.
pub(super) fn create_dir_with(path: &Path, sddl: &str) -> io::Result<()> {
    let security = Security::from_sddl(sddl)?;
    let attributes = security.attributes();
    let name = wide(crate::path::to_extended(path));
    // SAFETY: `name` is NUL-terminated; `attributes` and its descriptor outlive the call.
    unsafe { CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&attributes)) }.map_err(to_io)
}

/// Why a program was not started with administrator rights.
#[derive(Debug)]
pub(super) enum RunasError {
    /// The user declined the UAC prompt.
    Denied,
    Failed(io::Error),
}

/// Starts `exe` through UAC without a window. Blocks until the user answers.
pub(super) fn runas(exe: &Path, params: &[OsString]) -> Result<OwnedHandle, RunasError> {
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: balances the successful CoInitializeEx below on the same thread.
            unsafe { CoUninitialize() };
        }
    }
    // SAFETY: no reserved argument; ShellExecuteExW may use COM on this thread.
    let _com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .is_ok()
        .then_some(Com);

    let verb = wide("runas");
    let file = wide(exe);
    let parameters = wide(command_line(params).map_err(RunasError::Failed)?);
    let directory = wide(system_dir().map_err(RunasError::Failed)?);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        lpDirectory: PCWSTR(directory.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` has the right size and its strings are NUL-terminated and outlive
    // the call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| {
        if e.code() == ERROR_CANCELLED.to_hresult() {
            RunasError::Denied
        } else {
            RunasError::Failed(to_io(e))
        }
    })?;
    if info.hProcess.is_invalid() {
        return Err(RunasError::Failed(io::Error::other("no process handle")));
    }
    // SAFETY: with SEE_MASK_NOCLOSEPROCESS the caller owns the returned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess.0) })
}

/// Every parameter in quotes. A quote inside or a backslash before the closing quote
/// would change how the line is split, so they are refused.
pub(super) fn command_line(params: &[OsString]) -> io::Result<OsString> {
    let mut line = OsString::new();
    for param in params {
        let bytes = param.as_encoded_bytes();
        if bytes.contains(&b'"') || bytes.contains(&0) || bytes.ends_with(b"\\") {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if !line.is_empty() {
            line.push(OsStr::new(" "));
        }
        line.push("\"");
        line.push(param);
        line.push("\"");
    }
    Ok(line)
}
