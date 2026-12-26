//! Folders the user adds to the settings (SPEC-11 §4.16). They may be on a computer that does
//! not answer: Windows then waits for many seconds, the page does not.

use std::future::Future;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use sk_core::path::{starts_with_ci, to_extended};
use specta::Type;
use tauri::async_runtime::spawn_blocking;

use crate::error::CmdError;

/// How long a folder may take to answer.
const LIMIT: Duration = Duration::from_secs(2);

/// Whether a folder of `scan.extra_roots` is there now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RootState {
    /// It is there, though it may be closed to the user.
    Ok,
    /// This computer has no such folder. The config may have come on a flash drive.
    Missing,
    /// It has not answered in 2 seconds.
    NoAnswer,
}

/// State of every folder, in the same order. All of them are asked at once.
pub async fn check(folders: Vec<PathBuf>) -> Vec<RootState> {
    let asked: Vec<_> = folders
        .into_iter()
        .map(|folder| tauri::async_runtime::spawn(within_limit(list(folder))))
        .collect();
    let mut states = Vec::with_capacity(asked.len());
    for answer in asked {
        states.push(state_of(answer.await.ok().flatten()));
    }
    states
}

/// The folder as it gets into `scan.extra_roots`. `closed` are folders where the program does
/// not search for files of the user.
pub async fn new_root(folder: &str, closed: &[&Path]) -> Result<PathBuf, CmdError> {
    let folder = absolute(folder)?;
    if closed.iter().any(|closed| starts_with_ci(&folder, closed)) {
        return Err(CmdError::new("folder_not_allowed"));
    }
    match within_limit(list(folder.clone())).await {
        Some(Ok(())) => Ok(folder),
        _ => Err(CmdError::new("folder_unreadable")),
    }
}

/// The folder without a trailing separator; the root of a drive keeps it.
pub fn absolute(folder: &str) -> Result<PathBuf, CmdError> {
    if folder.trim().is_empty() {
        return Err(CmdError::new("empty_value"));
    }
    let folder: PathBuf = Path::new(folder).components().collect();
    if !folder.is_absolute() || folder.components().any(|part| part == Component::ParentDir) {
        return Err(CmdError::new("folder_unreadable"));
    }
    Ok(folder)
}

/// `None` if there is no answer in time. What was asked goes on, nobody waits for it.
async fn within_limit<T>(answer: impl Future<Output = T>) -> Option<T> {
    tokio::time::timeout(LIMIT, answer).await.ok()
}

/// Whether the folder can be listed. Its contents do not matter.
async fn list(folder: PathBuf) -> io::Result<()> {
    spawn_blocking(move || std::fs::read_dir(to_extended(&folder)).map(drop))
        .await
        .unwrap_or_else(|error| Err(io::Error::other(error)))
}

fn state_of(answer: Option<io::Result<()>>) -> RootState {
    match answer {
        None => RootState::NoAnswer,
        Some(Ok(())) => RootState::Ok,
        Some(Err(error)) if error.kind() == io::ErrorKind::PermissionDenied => RootState::Ok,
        Some(Err(_)) => RootState::Missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::async_runtime::block_on;

    #[test]
    fn states_come_in_the_order_of_the_folders() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file.txt");
        std::fs::write(&file, "").unwrap();
        let folders = vec![
            dir.path().join("gone"),
            dir.path().to_path_buf(),
            file,
            dir.path().to_path_buf(),
        ];
        assert_eq!(
            block_on(check(folders)),
            [
                RootState::Missing,
                RootState::Ok,
                RootState::Missing,
                RootState::Ok
            ]
        );
        assert_eq!(block_on(check(vec![])), []);
    }

    #[test]
    fn a_closed_folder_is_there() {
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(state_of(Some(Err(denied))), RootState::Ok);
    }

    /// The clock of tokio jumps to the end of the limit, so the test does not wait.
    #[tokio::test(start_paused = true)]
    async fn nobody_waits_longer_than_the_limit() {
        let started = tokio::time::Instant::now();
        let answer = within_limit(std::future::pending::<io::Result<()>>()).await;
        assert_eq!(state_of(answer), RootState::NoAnswer);
        assert_eq!(started.elapsed(), LIMIT);
    }

    #[test]
    fn a_new_root_is_a_readable_folder() {
        let dir = tempfile::tempdir().unwrap();
        let saves = dir.path().join("Saves");
        std::fs::create_dir(&saves).unwrap();
        let add = |folder: &str| {
            block_on(new_root(folder, &[&dir.path().join("Windows")])).map_err(|error| error.code)
        };
        let typed = format!("{}{}", saves.display(), std::path::MAIN_SEPARATOR);
        assert_eq!(add(&typed), Ok(saves));
        let closed = dir.path().join("windows").join("Temp");
        for (folder, code) in [
            (" ", "empty_value"),
            ("Saves", "folder_unreadable"),
            (
                &*dir.path().join("gone").to_string_lossy(),
                "folder_unreadable",
            ),
            (
                &*dir.path().join("..").to_string_lossy(),
                "folder_unreadable",
            ),
            (&*closed.to_string_lossy(), "folder_not_allowed"),
        ] {
            assert_eq!(add(folder), Err(code.to_owned()), "{folder}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_keeps_its_separator() {
        for (typed, folder) in [
            (r"D:\", r"D:\"),
            (r"D:\Games\", r"D:\Games"),
            (r"\\nas\share\saves\", r"\\nas\share\saves"),
        ] {
            assert_eq!(absolute(typed), Ok(PathBuf::from(folder)));
        }
    }
}
