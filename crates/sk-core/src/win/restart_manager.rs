//! Processes that hold files, found through Restart Manager (SPEC-02 §3.8).
//!
//! Only lists processes: `RmShutdown` and `RmRestart` are never called, so other
//! programs are not closed. Outside Windows the module is a stub: an empty list.

use std::io;
use std::path::PathBuf;

#[cfg(windows)]
use windows::core::{PCWSTR, PWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR};
#[cfg(windows)]
use windows::Win32::System::RestartManager::{
    RmConsole, RmCritical, RmEndSession, RmExplorer, RmGetList, RmMainWindow, RmOtherWindow,
    RmRegisterResources, RmService, RmStartSession, CCH_RM_SESSION_KEY, RM_APP_TYPE,
    RM_PROCESS_INFO,
};

/// Calls of `RmGetList` before giving up when the list keeps growing.
#[cfg(windows)]
const MAX_LIST_CALLS: usize = 8;

/// Longest path Restart Manager accepts, in UTF-16 units with the extended-length
/// prefix and without the NUL (`MAX_PATH - 1`). A longer one fails the whole session
/// with `ERROR_WRITE_FAULT`.
#[cfg(windows)]
const MAX_RM_PATH: usize = 259;

/// A process that uses at least one of the requested files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RmProcess {
    /// Process id.
    pub pid: u32,
    /// Executable name, e.g. `chrome.exe`; empty if the process has already exited.
    pub name: String,
    /// Application name from Restart Manager (`strAppName`), e.g. `Google Chrome`.
    pub app_name: String,
    /// Kind of the application.
    pub app_type: RmAppType,
}

/// Kind of an application (`RM_APP_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RmAppType {
    /// Not classified (`RmUnknownApp`), or a value unknown to SaveKeeper.
    Unknown,
    /// A program with a top-level window (`RmMainWindow`).
    MainWindow,
    /// A program with windows, but no top-level one (`RmOtherWindow`).
    OtherWindow,
    /// A Windows service (`RmService`).
    Service,
    /// Windows Explorer (`RmExplorer`).
    Explorer,
    /// A console program (`RmConsole`).
    Console,
    /// A critical system process (`RmCritical`).
    Critical,
}

/// Processes that use at least one of `paths` (absolute file paths).
///
/// One Restart Manager session per call; the list belongs to the whole session, so it
/// does not tell which process holds which file. Files that do not exist are not an error.
/// Paths too long for Restart Manager (over 255 characters) are skipped, so that they do
/// not hide the processes of the other files.
#[cfg(windows)]
pub fn processes_using(paths: &[PathBuf]) -> io::Result<Vec<RmProcess>> {
    let files: Vec<Vec<u16>> = paths
        .iter()
        .map(|path| super::wide(crate::path::to_extended(path)))
        .filter(|file| file.len() <= MAX_RM_PATH + 1)
        .collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let session = Session::start()?;
    session.register(&files)?;
    let infos = session.list()?;
    if infos.is_empty() {
        return Ok(Vec::new());
    }
    let names = super::system::process_names();
    Ok(infos
        .iter()
        .map(|info| {
            let pid = info.Process.dwProcessId;
            RmProcess {
                pid,
                name: names.get(&pid).cloned().unwrap_or_default(),
                app_name: super::from_wide(&info.strAppName)
                    .to_string_lossy()
                    .into_owned(),
                app_type: app_type(info.ApplicationType),
            }
        })
        .collect())
}

/// Processes that use the files (stub: always empty outside Windows).
#[cfg(not(windows))]
pub fn processes_using(_paths: &[PathBuf]) -> io::Result<Vec<RmProcess>> {
    Ok(Vec::new())
}

/// A Restart Manager session, ended on drop.
#[cfg(windows)]
struct Session {
    handle: u32,
}

#[cfg(windows)]
impl Session {
    fn start() -> io::Result<Self> {
        let mut handle = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        // SAFETY: `handle` is writable; `key` holds CCH_RM_SESSION_KEY characters and a NUL.
        check(unsafe { RmStartSession(&mut handle, None, PWSTR(key.as_mut_ptr())) })?;
        Ok(Self { handle })
    }

    /// Registers files given as NUL-terminated UTF-16 paths.
    fn register(&self, files: &[Vec<u16>]) -> io::Result<()> {
        let files: Vec<PCWSTR> = files.iter().map(|file| PCWSTR(file.as_ptr())).collect();
        // SAFETY: the session is open; the pointers are NUL-terminated strings owned by
        // the caller's vectors, which outlive the call.
        check(unsafe { RmRegisterResources(self.handle, Some(&files), None, None) })
    }

    fn list(&self) -> io::Result<Vec<RM_PROCESS_INFO>> {
        let mut infos: Vec<RM_PROCESS_INFO> = Vec::new();
        for _ in 0..MAX_LIST_CALLS {
            let mut needed = 0u32;
            let mut count = infos.len() as u32;
            let mut reboot_reasons = 0u32;
            // SAFETY: the session is open; `infos` holds `count` writable elements (with
            // `count == 0` the buffer is not written) and the counters are writable.
            let code = unsafe {
                RmGetList(
                    self.handle,
                    &mut needed,
                    &mut count,
                    Some(infos.as_mut_ptr()),
                    &mut reboot_reasons,
                )
            };
            if code != ERROR_MORE_DATA {
                check(code)?;
                infos.truncate(count as usize);
                return Ok(infos);
            }
            // The list may grow between the calls, hence the loop.
            infos.resize(needed as usize, RM_PROCESS_INFO::default());
        }
        check(ERROR_MORE_DATA)?;
        Ok(Vec::new())
    }
}

#[cfg(windows)]
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session was started by `start` and is not used afterwards.
        let _ = unsafe { RmEndSession(self.handle) };
    }
}

#[cfg(windows)]
fn check(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code.0 as i32))
    }
}

#[cfg(windows)]
#[allow(non_upper_case_globals)] // names of the Windows API constants
fn app_type(raw: RM_APP_TYPE) -> RmAppType {
    match raw {
        RmMainWindow => RmAppType::MainWindow,
        RmOtherWindow => RmAppType::OtherWindow,
        RmService => RmAppType::Service,
        RmExplorer => RmAppType::Explorer,
        RmConsole => RmAppType::Console,
        RmCritical => RmAppType::Critical,
        _ => RmAppType::Unknown,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs::{self, File};
    use std::path::Path;

    use super::*;

    /// A fresh temporary folder under `<workspace>/target/tmp`.
    fn temp_dir() -> io::Result<tempfile::TempDir> {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
        fs::create_dir_all(&base)?;
        tempfile::Builder::new()
            .prefix("sk-core-rm-")
            .tempdir_in(std::path::absolute(base)?)
    }

    fn own_exe_name() -> io::Result<String> {
        let exe = std::env::current_exe()?;
        let name = exe.file_name().ok_or(io::ErrorKind::NotFound)?;
        Ok(name.to_string_lossy().into_owned())
    }

    #[test]
    fn no_paths_no_processes() -> io::Result<()> {
        assert_eq!(processes_using(&[])?, Vec::new());
        Ok(())
    }

    #[test]
    fn free_and_missing_files_have_no_processes() -> io::Result<()> {
        let dir = temp_dir()?;
        let free = dir.path().join("free.sav");
        fs::write(&free, b"save")?;
        let missing = dir.path().join("missing.sav");
        assert_eq!(processes_using(&[free, missing])?, Vec::new());
        Ok(())
    }

    #[test]
    fn open_file_yields_its_process() -> io::Result<()> {
        let dir = temp_dir()?;
        let free = dir.path().join("free.sav");
        let held = dir.path().join("held.sav");
        fs::write(&free, b"save")?;
        let _holder = File::create(&held)?;

        let processes = processes_using(&[free, held])?;
        assert_eq!(processes.len(), 1, "{processes:?}");
        assert_eq!(processes[0].pid, std::process::id());
        assert_eq!(processes[0].name, own_exe_name()?);
        assert!(!processes[0].app_name.is_empty());
        Ok(())
    }

    #[test]
    fn longest_accepted_path_is_found() -> io::Result<()> {
        let dir = temp_dir()?;
        let deep = dir.path().join("d".repeat(100));
        let prefix = crate::path::to_extended(&deep).as_os_str().len() + 1;
        let held = deep.join("f".repeat(MAX_RM_PATH - prefix));
        fs::create_dir_all(crate::path::to_extended(&deep))?;
        let _holder = File::create(crate::path::to_extended(&held))?;

        let processes = processes_using(&[held])?;
        assert_eq!(processes.len(), 1, "{processes:?}");
        Ok(())
    }

    #[test]
    fn too_long_path_does_not_hide_other_files() -> io::Result<()> {
        let dir = temp_dir()?;
        let deep = dir.path().join("d".repeat(150)).join("e".repeat(150));
        fs::create_dir_all(crate::path::to_extended(&deep))?;
        let long = deep.join("held.sav");
        let _long_holder = File::create(crate::path::to_extended(&long))?;
        let held = dir.path().join("held.sav");
        let _holder = File::create(&held)?;

        assert_eq!(processes_using(std::slice::from_ref(&long))?, Vec::new());
        let processes = processes_using(&[long, held])?;
        assert_eq!(processes.len(), 1, "{processes:?}");
        assert_eq!(processes[0].pid, std::process::id());
        Ok(())
    }

    #[test]
    fn app_types_are_mapped() {
        assert_eq!(app_type(RmMainWindow), RmAppType::MainWindow);
        assert_eq!(app_type(RmCritical), RmAppType::Critical);
        assert_eq!(app_type(RM_APP_TYPE(42)), RmAppType::Unknown);
    }
}
