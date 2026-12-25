//! Logical drives and their volumes.

use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};

use super::device::{Device, QuietErrors};
use super::{from_wide, wide};
use crate::env::{DriveBus, DriveInfo, DriveKind, DriveMedia};

// GetDriveTypeW results.
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;

/// All logical drives. Volumes are queried only for fixed and removable drives,
/// so a disconnected network drive cannot block the scan (SPEC-02 §3.3).
pub(crate) fn drives() -> Vec<DriveInfo> {
    let _quiet = QuietErrors::new();
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| drive(char::from(b'A' + i)))
        .collect()
}

fn drive(letter: char) -> DriveInfo {
    let root = wide(format!(r"{letter}:\"));
    // SAFETY: `root` is NUL-terminated.
    let kind = match unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } {
        DRIVE_FIXED => DriveKind::Fixed,
        DRIVE_REMOVABLE => DriveKind::Removable,
        DRIVE_REMOTE => DriveKind::Network,
        DRIVE_CDROM => DriveKind::CdRom,
        _ => DriveKind::Unknown,
    };
    let mut info = DriveInfo {
        letter,
        kind,
        media: DriveMedia::Unknown,
        fs: None,
        label: None,
        volume_serial: None,
        total_bytes: 0,
        free_bytes: 0,
        bus: DriveBus::Unknown,
        disk_numbers: Vec::new(),
    };
    if !matches!(kind, DriveKind::Fixed | DriveKind::Removable) {
        return info;
    }

    let mut label = [0u16; 261];
    let mut fs = [0u16; 261];
    let mut serial = 0u32;
    // SAFETY: `root` is NUL-terminated; the buffers are writable slices.
    let volume = unsafe {
        GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            Some(&mut label),
            Some(&mut serial),
            None,
            None,
            Some(&mut fs),
        )
    };
    if volume.is_ok() {
        let label = from_wide(&label).to_string_lossy().into_owned();
        info.label = (!label.is_empty()).then_some(label);
        info.fs = Some(from_wide(&fs).to_string_lossy().into_owned());
        info.volume_serial = Some(serial);
    }

    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `root` is NUL-terminated; the outputs are valid u64 locations.
    if unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(root.as_ptr()),
            Some(&mut free),
            Some(&mut total),
            None,
        )
    }
    .is_ok()
    {
        info.free_bytes = free;
        info.total_bytes = total;
    }
    if let Some(device) = Device::open(&format!(r"\\.\{letter}:")) {
        info.media = device.media();
        info.bus = device.bus();
        info.disk_numbers = device.disk_numbers();
    }
    info
}
