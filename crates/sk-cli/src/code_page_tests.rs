//! The UTF-8 code page of the manifest (SPEC-14 §4.2) belongs to our process only. Console tools
//! still write in the OEM code page of the system (SPEC-06 §4.6). This test program has the same
//! manifest as `savekeeper-cli.exe`; the tests of the library crates have none.

use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[test]
fn oem_code_page_is_that_of_console_tools() {
    let manifest = sk_testkit::exe_manifest(&std::env::current_exe().unwrap());
    assert!(manifest.contains(">UTF-8</activeCodePage>"), "{manifest}");

    // A console of its own, as for the tools: `chcp` only prints its code page.
    let root = std::env::var("SystemRoot").unwrap();
    let output = Command::new(format!(r"{root}\System32\cmd.exe"))
        .args(["/d", "/c", "chcp"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .unwrap();
    // "Active code page: 437"; the text is localized, in bytes of that code page.
    let digits: Vec<u8> = output
        .stdout
        .iter()
        .copied()
        .filter(u8::is_ascii_digit)
        .collect();
    let of_tools: u32 = String::from_utf8(digits).unwrap().parse().unwrap();
    assert_eq!(sk_core::win::process::oem_code_page(), Some(of_tools));
}
