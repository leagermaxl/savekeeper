//! Icons of a window, each from the layer drawn for the scale of its screen (SPEC-14 §4.11).

use std::io;

/// The icons could not be set. The window keeps the ones it had.
#[derive(Debug, thiserror::Error)]
pub enum WindowIconError {
    /// The window is closed or was never there.
    #[error("there is no such window")]
    NoWindow,
    /// Windows did not name the size of an icon.
    #[error("the size of the icon for {dpi} DPI is unknown: {source}")]
    Size {
        /// DPI of the screen.
        dpi: u32,
        /// Answer of Windows.
        source: io::Error,
    },
    /// The exe has no such icon, or it is broken.
    #[error("cannot load the icon of {size} px: {source}")]
    Load {
        /// Side of the icon, px.
        size: i32,
        /// Answer of Windows.
        source: io::Error,
    },
    /// Not Windows.
    #[error("window icons exist only on Windows")]
    Unsupported,
}

/// Icons that a window uses now. Dropping them destroys them.
#[derive(Debug)]
pub struct WindowIcons {
    /// Never read, only kept alive.
    _icons: [sys::Icon; 2],
}

/// Loads the icon of the exe in the sizes for the DPI of the window and sets both window icons.
/// Keep the result while the window lives: dropping it destroys the icons.
///
/// The window must belong to a thread that handles messages, best of all to the calling one.
pub fn apply(hwnd: isize, resource_id: u16) -> Result<WindowIcons, WindowIconError> {
    let dpi = sys::dpi(hwnd)?;
    let icons = sys::set(hwnd, dpi, resource_id)?;
    Ok(WindowIcons { _icons: icons })
}

#[cfg(windows)]
mod sys {
    use std::io;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, LoadImageW, SendMessageW, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON,
        LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON, SYSTEM_METRICS_INDEX, WM_SETICON,
    };

    use super::WindowIconError;

    /// An icon handle that belongs to us. A number, so that it can move between threads: any
    /// thread of the process may use and destroy an icon.
    #[derive(Debug)]
    pub(super) struct Icon(pub(super) isize);

    impl Drop for Icon {
        fn drop(&mut self) {
            // SAFETY: the handle comes from `LoadImageW` without `LR_SHARED`, and nothing
            // else destroys it.
            if let Err(error) = unsafe { DestroyIcon(HICON(self.0 as _)) } {
                tracing::debug!(%error, "cannot destroy a window icon");
            }
        }
    }

    pub(super) fn dpi(hwnd: isize) -> Result<u32, WindowIconError> {
        // SAFETY: any value may be passed; the answer for what is not a window is 0.
        match unsafe { GetDpiForWindow(HWND(hwnd as _)) } {
            0 => Err(WindowIconError::NoWindow),
            dpi => Ok(dpi),
        }
    }

    /// Sets the small and the big icon for `dpi`. Both are loaded first: an error changes
    /// nothing.
    pub(super) fn set(
        hwnd: isize,
        dpi: u32,
        resource_id: u16,
    ) -> Result<[Icon; 2], WindowIconError> {
        let small = load(size(SM_CXSMICON, dpi)?, resource_id)?;
        let big = load(size(SM_CXICON, dpi)?, resource_id)?;
        for (kind, icon) in [(ICON_SMALL, &small), (ICON_BIG, &big)] {
            // SAFETY: the message has no pointers, and the icon lives until the caller drops it.
            unsafe {
                SendMessageW(
                    HWND(hwnd as _),
                    WM_SETICON,
                    Some(WPARAM(kind as usize)),
                    Some(LPARAM(icon.0)),
                )
            };
        }
        Ok([small, big])
    }

    fn size(metric: SYSTEM_METRICS_INDEX, dpi: u32) -> Result<i32, WindowIconError> {
        // SAFETY: only numbers are passed.
        match unsafe { GetSystemMetricsForDpi(metric, dpi) } {
            0 => Err(WindowIconError::Size {
                dpi,
                source: io::Error::last_os_error(),
            }),
            size => Ok(size),
        }
    }

    fn load(size: i32, resource_id: u16) -> Result<Icon, WindowIconError> {
        // `MAKEINTRESOURCE`: a number in place of a name.
        let name = PCWSTR(usize::from(resource_id) as *const u16);
        // SAFETY: the module is the running exe; `name` is a resource number, which Windows
        // does not read as a pointer. Without `LR_SHARED` the icon is ours.
        let icon = unsafe {
            GetModuleHandleW(None).and_then(|exe| {
                LoadImageW(
                    Some(exe.into()),
                    name,
                    IMAGE_ICON,
                    size,
                    size,
                    LR_DEFAULTCOLOR,
                )
            })
        };
        icon.map(|handle| Icon(handle.0 as isize))
            .map_err(|error| WindowIconError::Load {
                size,
                source: error.into(),
            })
    }
}

#[cfg(not(windows))]
mod sys {
    use super::WindowIconError;

    #[derive(Debug)]
    pub(super) struct Icon;

    pub(super) fn dpi(_: isize) -> Result<u32, WindowIconError> {
        Err(WindowIconError::Unsupported)
    }

    pub(super) fn set(_: isize, _: u32, _: u16) -> Result<[Icon; 2], WindowIconError> {
        Err(WindowIconError::Unsupported)
    }
}

#[cfg(windows)]
#[cfg(test)]
#[path = "window_icon_tests.rs"]
mod tests;
