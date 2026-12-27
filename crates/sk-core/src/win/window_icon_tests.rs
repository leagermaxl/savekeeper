//! The icons that a window gets are the layers of `icon.ico`, pixel by pixel.
//!
//! The test program has no icon, so the test adds the real one to a copy of itself and starts
//! the copy.

use std::path::Path;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER,
    DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetIconInfo, SendMessageW, HICON, ICONINFO, ICON_BIG,
    ICON_SMALL, RT_GROUP_ICON, RT_ICON, WINDOW_EX_STYLE, WM_GETICON, WS_OVERLAPPEDWINDOW,
};

use super::*;
use crate::win::wide;

const ID: u16 = 32512;
const IN_COPY: &str = "SK_TEST_WINDOW_ICON";

/// Entries of the directory of `icon.ico`, 16 bytes each, with the image of each.
fn layers(ico: &[u8]) -> Vec<(&[u8], &[u8])> {
    let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
    (0..count)
        .map(|index| {
            let at = 6 + 16 * index;
            let start = number(at + 12);
            (&ico[at..at + 16], &ico[start..start + number(at + 8)])
        })
        .collect()
}

fn icon_ico() -> Vec<u8> {
    let path = "../../app/src-tauri/icons/icon.ico";
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

/// Puts `ico` into `exe` as the icon `ID`, the way a resource compiler does.
fn add_icon(exe: &Path, ico: &[u8]) {
    let id = |number: u16| PCWSTR(usize::from(number) as *const u16);
    let exe = wide(exe);
    // The header as it is; in an entry the number of the resource replaces the offset.
    let mut group = ico[..6].to_vec();
    // SAFETY: the strings are NUL-terminated, every buffer has the given length and outlives
    // its call, the handle is used until `EndUpdateResourceW` only.
    unsafe {
        let update = BeginUpdateResourceW(PCWSTR(exe.as_ptr()), false).unwrap();
        for (number, (entry, image)) in (1_u16..).zip(layers(ico)) {
            group.extend_from_slice(&entry[..12]);
            group.extend_from_slice(&number.to_le_bytes());
            let (data, len) = (image.as_ptr().cast(), image.len() as u32);
            UpdateResourceW(update, RT_ICON, id(number), 0, Some(data), len).unwrap();
        }
        let (data, len) = (group.as_ptr().cast(), group.len() as u32);
        UpdateResourceW(update, RT_GROUP_ICON, id(ID), 0, Some(data), len).unwrap();
        EndUpdateResourceW(update, false).unwrap();
    }
}

/// The icon that the window answers with.
fn icon_of(window: HWND, kind: u32) -> HICON {
    // SAFETY: the message has no pointers.
    let icon = unsafe {
        SendMessageW(
            window,
            WM_GETICON,
            Some(WPARAM(kind as usize)),
            Some(LPARAM(0)),
        )
    };
    HICON(icon.0 as _)
}

/// Pixels in the order of a BMP layer: BGRA, the bottom row first. `None` if there is no such
/// icon or it has another size.
fn pixels(icon: HICON, size: i32) -> Option<Vec<u8>> {
    let mut info = ICONINFO::default();
    let mut format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the structures are valid for writing; the buffer has the size that the format
    // describes (32 bits a pixel); the bitmaps and the DC are ours and are freed once.
    unsafe {
        GetIconInfo(icon, &mut info).ok()?;
        let dc = CreateCompatibleDC(None);
        let ask = &mut format;
        assert_ne!(
            GetDIBits(dc, info.hbmColor, 0, 0, None, ask, DIB_RGB_COLORS),
            0
        );
        let found = (format.bmiHeader.biWidth, format.bmiHeader.biHeight);
        let mut pixels = vec![0_u8; (size * size * 4) as usize];
        if found == (size, size) {
            format.bmiHeader.biBitCount = 32;
            format.bmiHeader.biCompression = 0;
            let buffer = Some(pixels.as_mut_ptr().cast());
            let rows = GetDIBits(
                dc,
                info.hbmColor,
                0,
                size as u32,
                buffer,
                &mut format,
                DIB_RGB_COLORS,
            );
            assert_eq!(rows, size);
        }
        assert!(DeleteDC(dc).as_bool());
        assert!(DeleteObject(info.hbmColor.into()).as_bool());
        assert!(DeleteObject(info.hbmMask.into()).as_bool());
        (found == (size, size)).then_some(pixels)
    }
}

/// The window has the layers of `small` and `big` px.
fn assert_icons(window: HWND, ico: &[u8], small: u8, big: u8) {
    for (kind, size) in [(ICON_SMALL, small), (ICON_BIG, big)] {
        let layers = layers(ico);
        let (_, image) = layers.iter().find(|(entry, _)| entry[0] == size).unwrap();
        // After the header of the bitmap; the mask follows the pixels.
        let colors = &image[40..40 + usize::from(size).pow(2) * 4];
        let shown = pixels(icon_of(window, kind), size.into());
        assert!(shown.as_deref() == Some(colors), "not the layer {size}");
    }
}

#[test]
fn window_gets_the_layers_for_its_dpi() {
    if std::env::var_os(IN_COPY).is_some() {
        return in_copy();
    }
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("window-icon.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
    add_icon(&copy, &icon_ico());
    let name = concat!(module_path!(), "::window_gets_the_layers_for_its_dpi");
    let output = std::process::Command::new(&copy)
        .args(["--exact", name.split_once("::").unwrap().1])
        .env(IN_COPY, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("1 passed"), "{text}");
}

fn in_copy() {
    let ico = icon_ico();
    // SAFETY: a class of Windows, no parent and no parameter. The window is never shown.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("SaveKeeper test"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            100,
            100,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap();
    let hwnd = window.0 as isize;

    // This process is not DPI-aware: its windows have 96 DPI on every screen.
    assert_eq!(sys::dpi(hwnd).unwrap(), 96);
    let mut icons = apply(hwnd, ID).unwrap();
    assert_icons(window, &ico, 16, 32);

    // Other scales, as after `WM_DPICHANGED`: 125, 150, 200 % and back.
    for (dpi, small, big) in [(120, 20, 40), (144, 24, 48), (192, 32, 64), (96, 16, 32)] {
        let old = [ICON_SMALL, ICON_BIG].map(|kind| icon_of(window, kind));
        icons = WindowIcons {
            _icons: sys::set(hwnd, dpi, ID).unwrap(),
        };
        assert_icons(window, &ico, small, big);
        let mut info = ICONINFO::default();
        // SAFETY: `info` is valid for writing; the call only checks the handle.
        let alive = |icon| unsafe { GetIconInfo(icon, &mut info) }.is_ok();
        assert!(!old.into_iter().any(alive), "the old icons are destroyed");
    }

    // A failure keeps the icons.
    let error = apply(hwnd, 1234).unwrap_err();
    assert!(matches!(error, WindowIconError::Load { size: 16, .. }));
    assert_icons(window, &ico, 16, 32);
    drop(icons);
    // SAFETY: the window is ours and of this thread.
    unsafe { DestroyWindow(window) }.unwrap();
    assert!(matches!(apply(hwnd, ID), Err(WindowIconError::NoWindow)));
}
