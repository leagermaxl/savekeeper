//! Native message boxes and web pages, for when the program has no window of its own
//! (SPEC-14 §4.3).

use std::io;

/// Icon of a message box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// The program cannot go on.
    Error,
    /// The program goes on.
    Warning,
}

/// Shows `text` with the button «OK» and waits for the user.
pub fn message(title: &str, text: &str, icon: Icon) -> io::Result<()> {
    sys::message_box(title, text, icon, false).map(drop)
}

/// Shows `text` with the buttons «Yes» and «No», in the language of Windows, and waits for
/// the user. `true` for «Yes».
pub fn question(title: &str, text: &str, icon: Icon) -> io::Result<bool> {
    sys::message_box(title, text, icon, true)
}

/// Opens a web page in the browser. Only `https`: anything else could start a program.
pub fn open_page(url: &str) -> io::Result<()> {
    if !url.starts_with("https://") {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not https"));
    }
    sys::open(url)
}

#[cfg(windows)]
mod sys {
    use std::io;

    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_ICONERROR, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_YESNO,
        SW_SHOWNORMAL,
    };

    use super::Icon;
    use crate::win::com::Com;
    use crate::win::wide;

    /// `true` for «Yes».
    pub(super) fn message_box(
        title: &str,
        text: &str,
        icon: Icon,
        question: bool,
    ) -> io::Result<bool> {
        let (title, text) = (wide(title), wide(text));
        let icon = match icon {
            Icon::Error => MB_ICONERROR,
            Icon::Warning => MB_ICONWARNING,
        };
        let buttons = if question { MB_YESNO } else { MB_OK };
        // SAFETY: both strings are NUL-terminated and outlive the call; there is no owner.
        let answer = unsafe {
            MessageBoxW(
                None,
                PCWSTR(text.as_ptr()),
                PCWSTR(title.as_ptr()),
                buttons | icon | MB_SETFOREGROUND,
            )
        };
        if answer.0 == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(answer == IDYES)
    }

    pub(super) fn open(url: &str) -> io::Result<()> {
        let _com = Com::start();
        let (verb, url) = (wide("open"), wide(url));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            // The program may end right after the call.
            fMask: SEE_MASK_NOASYNC,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(url.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: `info` has the right size and its strings are NUL-terminated and outlive
        // the call.
        unsafe { ShellExecuteExW(&mut info) }.map_err(io::Error::from)
    }
}

#[cfg(not(windows))]
mod sys {
    use std::io;

    use super::Icon;

    pub(super) fn message_box(_: &str, _: &str, _: Icon, _: bool) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn open(_: &str) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The good case opens a browser, so it is checked by hand.
    #[test]
    fn only_web_pages_are_opened() {
        for bad in ["", "calc.exe", "http://example.com", "file:///C:/x.exe"] {
            let error = open_page(bad).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{bad}");
        }
    }
}
