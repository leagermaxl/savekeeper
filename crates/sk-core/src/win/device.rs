//! Storage device behind a volume: media, bus and physical disk numbers (SPEC-02 §3.3).
//!
//! Volumes are opened with zero access rights: that needs no elevation, reads nothing
//! from the disk and is enough for these control codes. Any failure means "unknown".

use std::ffi::c_void;
use std::mem::offset_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BusTypeAta, BusTypeAtapi, BusTypeMmc, BusTypeNvme, BusTypeRAID, BusTypeSCM, BusTypeSas,
    BusTypeSata, BusTypeScsi, BusTypeSsa, BusTypeUfs, BusTypeUsb, CreateFileW,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, STORAGE_BUS_TYPE,
};
use windows::Win32::System::Diagnostics::Debug::{
    SetThreadErrorMode, SEM_FAILCRITICALERRORS, THREAD_ERROR_MODE,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, StorageDeviceSeekPenaltyProperty,
    DEVICE_SEEK_PENALTY_DESCRIPTOR, DISK_EXTENT, IOCTL_STORAGE_QUERY_PROPERTY,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY, VOLUME_DISK_EXTENTS,
};
use windows::Win32::System::IO::DeviceIoControl;

use super::wide;
use crate::env::{DriveBus, DriveMedia};

/// `CTL_CODE(IOCTL_VOLUME_BASE, 0, METHOD_BUFFERED, FILE_ANY_ACCESS)`; missing in the
/// `windows` crate.
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;

/// No "insert a disk" dialogs on this thread (empty card readers) while it lives.
pub(super) struct QuietErrors {
    /// Mode to restore; `None` if it could not be changed.
    previous: Option<THREAD_ERROR_MODE>,
}

impl QuietErrors {
    pub(super) fn new() -> Self {
        let mut previous = THREAD_ERROR_MODE::default();
        // SAFETY: `previous` is writable and receives the old mode, restored on drop.
        let changed =
            unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&mut previous)) }.is_ok();
        Self {
            previous: changed.then_some(previous),
        }
    }
}

impl Drop for QuietErrors {
    fn drop(&mut self) {
        if let Some(previous) = self.previous {
            // SAFETY: restores the mode saved in `new`; no pointers are passed.
            let _ = unsafe { SetThreadErrorMode(previous, None) };
        }
    }
}

/// An open volume device, closed on drop.
pub(super) struct Device {
    handle: HANDLE,
}

/// Output of a control code.
struct Reply {
    /// Bytes written to the output buffer.
    len: usize,
    /// The buffer was too small for all data (`ERROR_MORE_DATA`).
    truncated: bool,
}

impl Device {
    /// Opens a volume such as `\\.\C:` or `\\?\Volume{...}` (no trailing backslash).
    pub(super) fn open(path: &str) -> Option<Self> {
        let path = wide(path);
        // SAFETY: `path` is NUL-terminated and outlives the call; no other pointers.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .ok()?;
        Some(Self { handle })
    }

    /// SSD or HDD by the seek penalty of the device.
    pub(super) fn media(&self) -> DriveMedia {
        const FLAG: usize = offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, IncursSeekPenalty);
        let mut out = [0u64; size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>().div_ceil(8)];
        match self
            .property(StorageDeviceSeekPenaltyProperty, &mut out)
            .and_then(|reply| u32_at(&out, reply.len, FLAG))
        {
            // The flag is one byte; the rest is padding.
            Some(flag) if flag & 0xff != 0 => DriveMedia::Hdd,
            Some(_) => DriveMedia::Ssd,
            None => DriveMedia::Unknown,
        }
    }

    /// Bus of the device. Only the fixed header of the descriptor is read, so the serial
    /// number and the product name behind it never reach the process.
    pub(super) fn bus(&self) -> DriveBus {
        const BUS: usize = offset_of!(STORAGE_DEVICE_DESCRIPTOR, BusType);
        let mut out = [0u64; size_of::<STORAGE_DEVICE_DESCRIPTOR>().div_ceil(8)];
        self.property(StorageDeviceProperty, &mut out)
            .and_then(|reply| u32_at(&out, reply.len, BUS))
            .map_or(DriveBus::Unknown, |raw| {
                bus_kind(STORAGE_BUS_TYPE(raw as i32))
            })
    }

    /// Numbers of the physical disks that hold the volume, sorted; empty if unknown.
    pub(super) fn disk_numbers(&self) -> Vec<u32> {
        read_disk_numbers(|out| self.control(IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, None, out))
    }

    fn property(&self, id: STORAGE_PROPERTY_ID, out: &mut [u64]) -> Option<Reply> {
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: id,
            QueryType: PropertyStandardQuery,
            ..Default::default()
        };
        self.control(IOCTL_STORAGE_QUERY_PROPERTY, Some(&query), out)
    }

    fn control(
        &self,
        code: u32,
        input: Option<&STORAGE_PROPERTY_QUERY>,
        out: &mut [u64],
    ) -> Option<Reply> {
        let mut returned = 0u32;
        // SAFETY: `handle` is open and synchronous (no OVERLAPPED); `input` points to a
        // struct of the passed size, `out` is writable for the passed number of bytes and
        // aligned for the 8-byte fields of the output structs.
        let result = unsafe {
            DeviceIoControl(
                self.handle,
                code,
                input.map(|query| std::ptr::from_ref(query).cast::<c_void>()),
                input.map_or(0, |_| size_of::<STORAGE_PROPERTY_QUERY>() as u32),
                Some(out.as_mut_ptr().cast::<c_void>()),
                u32::try_from(size_of_val(out)).ok()?,
                Some(&mut returned),
                None,
            )
        };
        let truncated = match result {
            Ok(()) => false,
            Err(e) if e.code() == ERROR_MORE_DATA.to_hresult() => true,
            Err(_) => return None,
        };
        Some(Reply {
            len: returned as usize,
            truncated,
        })
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: `handle` came from a successful `CreateFileW` and is closed only here.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

/// The `u32` at a byte offset (a multiple of 4) of a structure of `len` bytes
/// (little-endian, like every Windows target).
fn u32_at(words: &[u64], len: usize, offset: usize) -> Option<u32> {
    if offset + 4 > len {
        return None;
    }
    let word = *words.get(offset / 8)?;
    Some(if offset.is_multiple_of(8) {
        word as u32
    } else {
        (word >> 32) as u32
    })
}

/// Reads `VOLUME_DISK_EXTENTS` through `query`, with a larger buffer when the volume has
/// more extents. An incomplete answer is "unknown" (empty), not a partial list.
fn read_disk_numbers(mut query: impl FnMut(&mut [u64]) -> Option<Reply>) -> Vec<u32> {
    const FIRST: usize =
        offset_of!(VOLUME_DISK_EXTENTS, Extents) + offset_of!(DISK_EXTENT, DiskNumber);
    const STEP: usize = size_of::<DISK_EXTENT>();
    for extents in [8, 128, 4096] {
        let mut out = vec![0u64; (FIRST + STEP * extents).div_ceil(8)];
        let Some(reply) = query(&mut out) else {
            return Vec::new();
        };
        if reply.truncated {
            continue;
        }
        let count = u32_at(&out, reply.len, 0).unwrap_or(0) as usize;
        let numbers: Option<Vec<u32>> = (0..count)
            .map(|i| u32_at(&out, reply.len, FIRST + STEP * i))
            .collect();
        let mut numbers = numbers.unwrap_or_default();
        numbers.sort_unstable();
        numbers.dedup();
        return numbers;
    }
    Vec::new()
}

/// Buses that do not tell whether the disk is inside the computer (virtual disks, Storage
/// Spaces, iSCSI, Fibre Channel, FireWire, SD) are unknown.
#[allow(non_upper_case_globals)] // names of the Windows API constants
fn bus_kind(raw: STORAGE_BUS_TYPE) -> DriveBus {
    match raw {
        BusTypeUsb => DriveBus::Usb,
        BusTypeScsi | BusTypeAtapi | BusTypeAta | BusTypeSsa | BusTypeRAID | BusTypeSas
        | BusTypeSata | BusTypeMmc | BusTypeNvme | BusTypeSCM | BusTypeUfs => DriveBus::Internal,
        _ => DriveBus::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Storage::FileSystem::{
        BusType1394, BusTypeFileBackedVirtual, BusTypeSd, BusTypeSpaces, BusTypeUnknown,
        BusTypeVirtual, BusTypeiScsi,
    };

    use super::*;

    /// A driver that answers with one extent on each of `disks`.
    fn extents(disks: &[u32], out: &mut [u64]) -> Option<Reply> {
        out[0] = disks.len() as u64;
        let fits = (out.len() - 1) / 3;
        for (i, disk) in disks.iter().take(fits).enumerate() {
            // Garbage in the padding after the number must be ignored.
            out[1 + 3 * i] = 0xdead_beef_0000_0000 | u64::from(*disk);
        }
        Some(Reply {
            len: 8 + 24 * disks.len().min(fits),
            truncated: disks.len() > fits,
        })
    }

    #[test]
    fn disk_numbers_of_simple_and_spanned_volumes() {
        assert_eq!(read_disk_numbers(|out| extents(&[2], out)), [2]);
        assert_eq!(read_disk_numbers(|out| extents(&[3, 0, 3], out)), [0, 3]);
    }

    #[test]
    fn more_extents_than_the_buffer_are_read_again() {
        let disks: Vec<u32> = (0..100).rev().collect();
        let mut calls = 0;
        let numbers = read_disk_numbers(|out| {
            calls += 1;
            extents(&disks, out)
        });
        assert_eq!(numbers, (0..100).collect::<Vec<_>>());
        assert_eq!(calls, 2);
    }

    #[test]
    fn failed_or_incomplete_extents_are_unknown() {
        assert!(read_disk_numbers(|_| None).is_empty());
        let short = |len, truncated| {
            read_disk_numbers(move |out| {
                extents(&[1, 2], out)?;
                Some(Reply { len, truncated })
            })
        };
        assert!(short(0, false).is_empty());
        assert!(short(32, false).is_empty());
        // Never enough room: the loop ends.
        assert!(short(56, true).is_empty());
        assert_eq!(short(56, false), [1, 2]);
    }

    #[test]
    fn bus_types() {
        assert_eq!(bus_kind(BusTypeUsb), DriveBus::Usb);
        for bus in [BusTypeSata, BusTypeNvme, BusTypeRAID, BusTypeSas] {
            assert_eq!(bus_kind(bus), DriveBus::Internal);
        }
        for bus in [
            BusTypeUnknown,
            BusTypeVirtual,
            BusTypeFileBackedVirtual,
            BusTypeSpaces,
            BusTypeiScsi,
            BusType1394,
            BusTypeSd,
            STORAGE_BUS_TYPE(1000),
        ] {
            assert_eq!(bus_kind(bus), DriveBus::Unknown);
        }
    }

    #[test]
    fn missing_device_is_none_and_the_null_device_is_unknown() {
        assert!(Device::open(r"\\.\SaveKeeperNoSuchDevice").is_none());
        // Opens, but supports none of the control codes.
        let null = Device::open(r"\\.\NUL").unwrap();
        assert_eq!(null.media(), DriveMedia::Unknown);
        assert_eq!(null.bus(), DriveBus::Unknown);
        assert!(null.disk_numbers().is_empty());
    }
}
