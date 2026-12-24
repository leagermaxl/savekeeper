//! The log of the helper, `savekeeper-data/logs/elevated-<date>.log`.

use std::fs::File;
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, sync_channel, Sender, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use time::OffsetDateTime;
use windows::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

use super::guard::{self, is_exact};
use super::os::{is_disk_file, Caller};
use crate::path::to_extended;

/// Writes lines from a thread of its own: a file that somebody keeps from being opened
/// or written never stops the task. Lines hold no paths and no output of `pnputil`.
#[derive(Debug, Clone)]
pub(super) struct Log(Sender<Entry>);

#[derive(Debug)]
enum Entry {
    Line(String),
    /// Answered when all lines before it are written.
    Flush(SyncSender<()>),
}

impl Log {
    /// Starts the thread; it opens the log in the first data folder of a program with
    /// this `exe` that allows it. Without a file the lines are dropped.
    pub(super) fn start(caller: Arc<Caller>, exe: Option<PathBuf>) -> Self {
        let (sender, receiver) = channel();
        // Without the thread the receiver is gone and the lines are dropped.
        let _ = std::thread::Builder::new()
            .name("sk-elevation-log".to_owned())
            .spawn(move || {
                let mut file = exe.and_then(|exe| {
                    guard::data_dirs(&caller, &exe)
                        .iter()
                        .find_map(|dir| open(&caller, &dir.join("logs").join(file_name())).ok())
                });
                for entry in receiver {
                    match (entry, &mut file) {
                        (Entry::Line(line), Some(file)) => {
                            let _ = file.write_all(line.as_bytes());
                        }
                        (Entry::Line(_), None) => {}
                        (Entry::Flush(done), _) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        Self(sender)
    }

    pub(super) fn line(&self, text: &str) {
        let now = OffsetDateTime::now_utc();
        let line = format!("{now} [{}] {text}\n", std::process::id());
        let _ = self.0.send(Entry::Line(line));
    }

    /// Waits until the lines are written, at most `limit`.
    pub(super) fn flush(&self, limit: Duration) {
        let (done, written) = sync_channel(1);
        if self.0.send(Entry::Flush(done)).is_ok() {
            let _ = written.recv_timeout(limit);
        }
    }
}

pub(super) fn file_name() -> String {
    format!("elevated-{}.log", OffsetDateTime::now_utc().date())
}

/// Opened with the rights of the caller. Anything but a regular file at exactly this
/// path is refused before the first write.
pub(super) fn open(caller: &Caller, path: &Path) -> io::Result<File> {
    let file = caller.run_as(|| {
        guard::options()
            .append(true)
            .create(true)
            .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
            .open(to_extended(path))
    })?;
    if !is_disk_file(&file) || !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    is_exact(&file, path).map_err(io::Error::other)?;
    Ok(file)
}
