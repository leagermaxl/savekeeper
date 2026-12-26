//! Whether a drive letter means the same disk as in the backup (SPEC-13 §4.2).

use std::path::Path;

use sk_backup::BackupManifest;
use sk_core::env::{DriveInfo, DriveKind, Environment, KnownFolder};
use sk_core::template::Token;

/// Whether files can go to the drive: it is there, and it is not an optical one.
pub(super) fn usable(env: &Environment, letter: char) -> bool {
    find(env, letter).is_some()
}

fn find(env: &Environment, letter: char) -> Option<&DriveInfo> {
    env.drives
        .iter()
        .find(|drive| drive.letter == letter && drive.kind != DriveKind::CdRom)
}

/// Whether the drive is missing or is another disk now. The system drive is always the same
/// one: installing Windows gives it a new serial number.
pub(super) fn changed(manifest: &BackupManifest, env: &Environment, letter: char) -> bool {
    let Some(now) = find(env, letter) else {
        return true;
    };
    let mut drives = manifest.environment.drives.iter();
    let Some(before) = drives.find(|drive| drive.letter == letter) else {
        return false;
    };
    if was_system(manifest, letter) && is_system(env, letter) {
        return false;
    }
    match (before.volume_serial, now.volume_serial) {
        (Some(before), Some(now)) => before != now,
        _ => before.label.is_some() && now.label.is_some() && before.label != now.label,
    }
}

/// The letter that the volume `letter` of the backup has here, if it is another one.
pub(super) fn moved(manifest: &BackupManifest, env: &Environment, letter: char) -> Option<char> {
    if !changed(manifest, env, letter) {
        return None;
    }
    let mut drives = manifest.environment.drives.iter();
    let serial = drives.find(|drive| drive.letter == letter)?.volume_serial?;
    let mut same = env.drives.iter().filter(|drive| {
        drive.volume_serial == Some(serial)
            && drive.letter != letter
            && drive.kind != DriveKind::CdRom
    });
    let now = same.next()?.letter;
    // Copies of a disk have the same number.
    same.next().is_none().then_some(now)
}

fn was_system(manifest: &BackupManifest, letter: char) -> bool {
    let folders = &manifest.environment.known_folders;
    let windows = folders.get(&KnownFolder::WinDir);
    windows.and_then(|template| template.tokens().next()) == Some(Token::Drive(letter))
}

fn is_system(env: &Environment, letter: char) -> bool {
    let windows = env
        .known_folder(KnownFolder::WinDir)
        .map(Path::to_string_lossy);
    windows.is_some_and(|path| {
        let mut chars = path.chars();
        chars.next().map(|c| c.to_ascii_uppercase()) == Some(letter) && chars.next() == Some(':')
    })
}
