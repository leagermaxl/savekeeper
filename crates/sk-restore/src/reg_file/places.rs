//! Keys that a restore does not write, and those that the user should know of (SPEC-13 §4.4).

use sk_core::registry::normalize_key;

use super::fold;
use crate::plan::BlockReason;

/// Longest name of a key, and most names in a path.
const MAX_NAME: usize = 255;
const MAX_DEPTH: usize = 512;

/// Policies: they are set by an administrator, and restrict what the user can do.
const PROTECTED: [&str; 2] = [
    r"SOFTWARE\POLICIES",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\POLICIES",
];

/// What is written there may be started by Windows later: at the logon, or when a file or a
/// link is opened.
const STARTING: [&str; 15] = [
    r"CONTROL PANEL\DESKTOP",
    r"ENVIRONMENT",
    r"SOFTWARE\CLASSES",
    r"SOFTWARE\MICROSOFT\COMMAND PROCESSOR",
    r"SOFTWARE\MICROSOFT\OFFICE TEST\SPECIAL\PERF",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\APP PATHS",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\EXPLORER\SHELL FOLDERS",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\EXPLORER\USER SHELL FOLDERS",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\RUN",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\RUNONCE",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\RUNONCEEX",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\RUNSERVICES",
    r"SOFTWARE\MICROSOFT\WINDOWS\CURRENTVERSION\RUNSERVICESONCE",
    r"SOFTWARE\MICROSOFT\WINDOWS NT\CURRENTVERSION\WINDOWS",
    r"SOFTWARE\MICROSOFT\WINDOWS NT\CURRENTVERSION\WINLOGON",
];

/// Whether `path` is `key` or below it; both folded.
fn is_in(path: &str, key: &str) -> bool {
    path.strip_prefix(key)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// The folded path; the part for 32-bit programs counts as the other one.
fn canonical(path: &str) -> String {
    let path = fold(path);
    match path.strip_prefix(r"SOFTWARE\WOW6432NODE\") {
        Some(rest) => format!(r"SOFTWARE\{rest}"),
        None => path,
    }
}

/// The key of a finding, normalized, if a restore may write to it.
pub(crate) fn check_key(key: &str) -> Result<String, BlockReason> {
    let key = normalize_key(key);
    if key.is_empty() || is_protected(&key) {
        return Err(BlockReason::ProtectedLocation);
    }
    match is_path(&key) {
        true => Ok(key),
        false => Err(BlockReason::InvalidPath),
    }
}

/// Whether nothing is restored to this key.
pub(super) fn is_protected(path: &str) -> bool {
    let path = canonical(path);
    PROTECTED.iter().any(|key| is_in(&path, key))
}

/// Whether a value in this key may be a command.
pub(crate) fn starts_programs(path: &str) -> bool {
    let path = canonical(path);
    // Copies of values that old programs wanted to write to `HKEY_LOCAL_MACHINE`.
    if is_in(&path, r"SOFTWARE\CLASSES\VIRTUALSTORE") {
        return false;
    }
    // Of any version and program: `…\Office\Excel\Addins`, `…\Office\16.0\Outlook\Addins`.
    let is_office = is_in(&path, r"SOFTWARE\MICROSOFT\OFFICE");
    if is_office && path.split('\\').any(|name| name == "ADDINS") {
        return true;
    }
    STARTING.iter().any(|key| is_in(&path, key))
}

/// Whether it can be the path of a key.
pub(super) fn is_path(path: &str) -> bool {
    let is_name = |name: &str| {
        let length = name.encode_utf16().count();
        (1..=MAX_NAME).contains(&length) && !name.contains(['\0', '\r', '\n'])
    };
    path.split('\\').count() <= MAX_DEPTH && path.split('\\').all(is_name)
}
