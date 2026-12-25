//! With a real console: every test runs again in a child process with an own console that
//! has no window, and gives it input records as a keyboard does. The console, keyboard and
//! clipboard of the user are not used.

// Helpers outside `#[test]` functions are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::fs::OpenOptions;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::System::Console::{
    GetNumberOfConsoleInputEvents, WriteConsoleInputW, INPUT_RECORD, INPUT_RECORD_0, KEY_EVENT,
    KEY_EVENT_RECORD, KEY_EVENT_RECORD_0,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use super::*;

const CHILD: &str = "SK_TEST_HIDDEN_INPUT";
const VK_MENU: u16 = 0x12;
const VK_BACK: u16 = 0x08;
const VK_RETURN: u16 = 0x0D;

/// Whether this is the child; otherwise runs `test` in one and checks that it passed.
fn in_child(test: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let name = format!("{}::{test}", module_path!().split_once("::").unwrap().1);
    let output = Command::new(std::env::current_exe().unwrap())
        .args([&name, "--exact", "--nocapture"])
        .env(CHILD, "1")
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}\n{errors}");
    assert!(text.contains("1 passed"), "{text}\n{errors}");
    false
}

/// The input of the console of this process.
fn console() -> OwnedHandle {
    let mut options = OpenOptions::new();
    let input = options.read(true).write(true).open("CONIN$").unwrap();
    input.into()
}

fn key(down: bool, code: u16, unit: u16) -> INPUT_RECORD {
    INPUT_RECORD {
        EventType: KEY_EVENT as u16,
        Event: INPUT_RECORD_0 {
            KeyEvent: KEY_EVENT_RECORD {
                bKeyDown: down.into(),
                wRepeatCount: 1,
                wVirtualKeyCode: code,
                wVirtualScanCode: 0,
                uChar: KEY_EVENT_RECORD_0 { UnicodeChar: unit },
                dwControlKeyState: 0,
            },
        },
    }
}

fn press(code: u16, unit: u16) -> [INPUT_RECORD; 2] {
    [key(true, code, unit), key(false, code, unit)]
}

fn typed(text: &str) -> Vec<INPUT_RECORD> {
    text.encode_utf16()
        .flat_map(|unit| press(0, unit))
        .collect()
}

/// Alt+numpad: the character is in the release of Alt only.
fn alt_code(c: char) -> [INPUT_RECORD; 2] {
    let mut units = [0; 2];
    let units = c.encode_utf16(&mut units);
    assert_eq!(units.len(), 1);
    [key(true, VK_MENU, 0), key(false, VK_MENU, units[0])]
}

fn enter() -> [INPUT_RECORD; 2] {
    press(VK_RETURN, 0x0D)
}

fn send(input: &OwnedHandle, records: &[INPUT_RECORD]) {
    let mut written = 0;
    // SAFETY: the handle is open, `records` and `written` outlive the call.
    unsafe { WriteConsoleInputW(handle(input), records, &mut written) }.unwrap();
    assert_eq!(written as usize, records.len());
}

/// The line as a plain string.
fn read(reader: &HiddenInput) -> Option<String> {
    reader.read_line().unwrap().map(|line| line.to_string())
}

fn hidden(input: &OwnedHandle) -> HiddenInput {
    HiddenInput::of(input.try_clone().unwrap()).unwrap()
}

/// Every way a character can come from the keyboard ends up in the line.
#[test]
fn whole_line_arrives() {
    if !in_child("whole_line_arrives") {
        return;
    }
    let input = console();
    let before = console_mode(&input).unwrap();
    let reader = hidden(&input);

    let mut records = typed("aЖ 語");
    records.extend(alt_code('é'));
    records.extend(alt_code('ß'));
    // Outside the BMP, as two presses and as two releases of Alt.
    records.extend(typed("😀"));
    records.extend("🔑".encode_utf16().map(|unit| key(false, VK_MENU, unit)));
    records.extend(typed("xy"));
    records.extend(press(VK_BACK, 0x08));
    records.extend(enter());
    // The next line stays for the next call.
    records.extend(typed("second"));
    records.extend(enter());
    send(&input, &records);
    assert_eq!(read(&reader).as_deref(), Some("aЖ 語éß😀🔑x"));
    assert_eq!(read(&reader).as_deref(), Some("second"));

    // The longest line; one character more is refused, not cut off.
    let long = "ы".repeat(MAX_UNITS - 3);
    let mut records = typed(&long);
    records.extend(enter());
    let writer = std::thread::spawn(move || send(&console(), &records));
    assert!(read(&reader).as_deref() == Some(&long));
    writer.join().unwrap();
    for more in [1, 1000] {
        let mut records = typed(&"ы".repeat(long.chars().count() + more));
        records.extend(enter());
        let writer = std::thread::spawn(move || send(&console(), &records));
        let error = reader.read_line().unwrap_err();
        assert_eq!(error.to_string(), "too long");
        writer.join().unwrap();
    }

    // Nothing is replaced silently.
    let mut records = press(0, 0xD83D).to_vec();
    records.extend(enter());
    send(&input, &records);
    let error = reader.read_line().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);

    drop(reader);
    assert_eq!(console_mode(&input).unwrap(), before);
}

#[test]
fn mode_is_restored() {
    if !in_child("mode_is_restored") {
        return;
    }
    let input = console();
    let before = console_mode(&input).unwrap() | ENABLE_VIRTUAL_TERMINAL_INPUT;
    set_console_mode(&input, before).unwrap();
    assert!(before.contains(ENABLE_ECHO_INPUT));

    let reader = hidden(&input);
    let now = console_mode(&input).unwrap();
    assert!(!now.contains(ENABLE_ECHO_INPUT) && !now.contains(ENABLE_VIRTUAL_TERMINAL_INPUT));
    assert!(now.contains(ENABLE_LINE_INPUT) && now.contains(ENABLE_PROCESSED_INPUT));
    let panicked = std::thread::spawn(move || {
        let _reader = reader;
        panic!("expected");
    });
    assert!(panicked.join().is_err());
    assert_eq!(console_mode(&input).unwrap(), before);

    // The user gives up while a thread still waits for the line.
    let reader = Arc::new(hidden(&input));
    let waiting = Arc::clone(&reader);
    let thread = std::thread::spawn(move || read(&waiting));
    send(&input, &typed("half"));
    // The keys are taken, so the thread is inside the call.
    let deadline = Instant::now() + Duration::from_secs(10);
    while pending(&input) > 0 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    reader.restore();
    assert!(!thread.is_finished());
    assert_eq!(console_mode(&input).unwrap(), before);
    send(&input, &enter());
    assert_eq!(thread.join().unwrap().as_deref(), Some("half"));
    assert_eq!(console_mode(&input).unwrap(), before);
}

fn pending(input: &OwnedHandle) -> u32 {
    let mut count = 0;
    // SAFETY: the handle is open, `count` outlives the call.
    unsafe { GetNumberOfConsoleInputEvents(handle(input), &mut count) }.unwrap();
    count
}

#[test]
fn only_a_console_is_accepted() {
    let (reader, _writer) = io::pipe().unwrap();
    assert!(HiddenInput::of(reader.into()).is_err());
}
