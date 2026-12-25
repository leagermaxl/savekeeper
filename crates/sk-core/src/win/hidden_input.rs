//! A line typed in the console without showing it, for passphrases (SPEC-01 §4.9).
//!
//! Windows itself edits the line (`ENABLE_LINE_INPUT`), so characters that are not a plain
//! key press arrive too: Alt+numpad codes come with the release of Alt, and characters
//! outside the BMP as two events. A program that reads single keys loses them easily.
//!
//! Outside Windows this is a stub: [`HiddenInput::open`] always fails.

use std::io;

use zeroize::Zeroizing;

#[cfg(windows)]
use std::os::windows::io::{AsHandle, AsRawHandle, OwnedHandle};

#[cfg(windows)]
use windows::Win32::Foundation::{SetLastError, ERROR_OPERATION_ABORTED, HANDLE, WIN32_ERROR};
#[cfg(windows)]
use windows::Win32::System::Console::{
    GetConsoleMode, ReadConsoleW, SetConsoleMode, CONSOLE_MODE, ENABLE_ECHO_INPUT,
    ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, ENABLE_VIRTUAL_TERMINAL_INPUT,
};

/// UTF-16 units of the longest line with its line break. The console drops what does not
/// fit into the buffer of the caller, without an error.
#[cfg(windows)]
const MAX_UNITS: usize = 16 * 1024;

/// The console input with the echo off, until [`restore`](Self::restore) or drop.
///
/// Can be shared: one thread waits in [`read_line`](Self::read_line), another one restores
/// the console when the user gives up.
#[derive(Debug)]
pub struct HiddenInput {
    #[cfg(windows)]
    input: OwnedHandle,
    /// The mode before [`open`](Self::open).
    #[cfg(windows)]
    mode: CONSOLE_MODE,
}

#[cfg(windows)]
impl HiddenInput {
    /// Switches the echo of standard input off. An error if that is not a Windows console,
    /// e.g. a pipe or the terminal of MSYS.
    pub fn open() -> io::Result<Self> {
        Self::of(io::stdin().as_handle().try_clone_to_owned()?)
    }

    fn of(input: OwnedHandle) -> io::Result<Self> {
        let mode = console_mode(&input)?;
        let hidden =
            CONSOLE_MODE(mode.0 & !(ENABLE_ECHO_INPUT.0 | ENABLE_VIRTUAL_TERMINAL_INPUT.0))
                | ENABLE_LINE_INPUT
                | ENABLE_PROCESSED_INPUT;
        set_console_mode(&input, hidden)?;
        Ok(Self { input, mode })
    }

    /// Waits for a line; returns it without the line break. `None`: Ctrl+C was pressed.
    ///
    /// Nothing is replaced or left out: text that is not valid UTF-16 is an error, and so is
    /// a line of more than about 16,000 characters. The buffers are zeroed: the line is a
    /// secret.
    pub fn read_line(&self) -> io::Result<Option<Zeroizing<String>>> {
        const LF: u16 = b'\n' as u16;
        const CR: u16 = b'\r' as u16;
        // With their full size at once: growing would leave copies in the memory.
        let mut line = Zeroizing::new(Vec::with_capacity(MAX_UNITS));
        let mut part = Zeroizing::new(vec![0u16; MAX_UNITS]);
        let mut too_long = false;
        while line.last() != Some(&LF) {
            let mut read = 0u32;
            // SAFETY: the handle is open while `self` lives; `part` is writable for its whole
            // length, which is passed, and `read` outlives the call.
            let result = unsafe {
                // Ctrl+C is reported as a success without characters and this last error.
                SetLastError(WIN32_ERROR(0));
                ReadConsoleW(
                    handle(&self.input),
                    part.as_mut_ptr().cast(),
                    part.len() as u32,
                    &mut read,
                    None,
                )
            };
            let last_error = io::Error::last_os_error();
            result.map_err(io::Error::from)?;
            if read == 0 {
                if last_error.raw_os_error() == Some(ERROR_OPERATION_ABORTED.0 as i32) {
                    return Ok(None);
                }
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            too_long |= line.len() + read as usize >= MAX_UNITS;
            if too_long {
                // The rest of the line is read, but not kept.
                line.clear();
            }
            line.extend(part.iter().take(read as usize));
        }
        if too_long {
            // A full buffer looks the same whether something was dropped or not.
            return Err(io::Error::new(io::ErrorKind::InvalidData, "too long"));
        }
        line.pop();
        if line.last() == Some(&CR) {
            line.pop();
        }
        // A UTF-16 unit takes at most three bytes in UTF-8.
        let mut text = Zeroizing::new(String::with_capacity(line.len() * 3));
        for c in char::decode_utf16(line.iter().copied()) {
            // Without the text in the error.
            text.push(
                c.map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid characters"))?,
            );
        }
        Ok(Some(text))
    }

    /// Gives the console its mode back, also while another thread is in
    /// [`read_line`](Self::read_line). Errors are ignored: the console may be gone.
    pub fn restore(&self) {
        let _ = set_console_mode(&self.input, self.mode);
    }
}

#[cfg(windows)]
impl Drop for HiddenInput {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(windows)]
fn handle(input: &OwnedHandle) -> HANDLE {
    HANDLE(input.as_raw_handle())
}

#[cfg(windows)]
fn console_mode(input: &OwnedHandle) -> io::Result<CONSOLE_MODE> {
    let mut mode = CONSOLE_MODE::default();
    // SAFETY: the handle is open, `mode` outlives the call.
    unsafe { GetConsoleMode(handle(input), &mut mode) }?;
    Ok(mode)
}

#[cfg(windows)]
fn set_console_mode(input: &OwnedHandle, mode: CONSOLE_MODE) -> io::Result<()> {
    // SAFETY: the handle is open; the call takes no pointers.
    unsafe { SetConsoleMode(handle(input), mode) }?;
    Ok(())
}

/// Stub outside Windows: there is no hidden input.
#[cfg(not(windows))]
impl HiddenInput {
    /// Always an error.
    pub fn open() -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Never called: there is no value of this type.
    pub fn read_line(&self) -> io::Result<Option<Zeroizing<String>>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Does nothing.
    pub fn restore(&self) {}
}

#[cfg(all(test, windows))]
#[path = "hidden_input_tests.rs"]
mod tests;
