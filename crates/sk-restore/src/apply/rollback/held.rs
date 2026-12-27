//! Files that nobody can swap while they are looked at.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

use sk_core::path::to_extended;

/// How a file or folder is opened. A link is opened itself, and nothing is downloaded.
#[derive(Clone, Copy)]
pub(super) enum Hold {
    /// To read a file and maybe delete it. Until it is closed nobody else can write, move or
    /// delete it: what was read is what is deleted.
    Content,
    /// To be sure that a file can be moved: nobody can forbid it any more.
    Move,
    /// To delete a folder if it is empty.
    Folder,
}

#[cfg(windows)]
pub(super) fn hold(path: &Path, how: Hold) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const GENERIC_READ: u32 = 0x8000_0000;
    const DELETE: u32 = 0x0001_0000;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_OPEN_NO_RECALL: u32 = 0x0010_0000;
    let (access, share) = match how {
        Hold::Content => (GENERIC_READ | DELETE, FILE_SHARE_READ),
        Hold::Move | Hold::Folder => (FILE_READ_ATTRIBUTES | DELETE, FILE_SHARE_ALL),
    };
    let flags = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;
    let flags = match how {
        Hold::Folder => flags | FILE_FLAG_BACKUP_SEMANTICS,
        Hold::Content | Hold::Move => flags,
    };
    OpenOptions::new()
        .access_mode(access)
        .share_mode(share)
        .custom_flags(flags)
        .open(to_extended(path))
}

/// Without a Windows there is nothing to hold a file with.
#[cfg(not(windows))]
pub(super) fn hold(path: &Path, _: Hold) -> io::Result<File> {
    OpenOptions::new().read(true).open(to_extended(path))
}
