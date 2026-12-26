//! What the program is started for (SPEC-14 §4.4).

use std::ffi::{OsStr, OsString};

use sk_core::win::elevation::{HelperRequest, HELPER_OPTION};

/// The mode chosen by the command line.
#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    /// The window.
    Gui,
    /// `--version`.
    Version,
    /// `--elevated-helper`: one task with administrator rights, no window.
    ElevatedHelper(HelperRequest),
}

impl Mode {
    /// Reads the arguments after the program name. Unknown ones change nothing.
    ///
    /// A command line that names the helper in any way never opens a window: it could have
    /// administrator rights. If it is not exactly what the broker writes, it is refused.
    pub fn new(args: impl Iterator<Item = OsString>) -> Self {
        let args: Vec<OsString> = args.collect();
        if args.iter().any(|arg| names_helper(arg)) {
            let request = HelperRequest::parse(args.into_iter());
            return Self::ElevatedHelper(request.unwrap_or(HelperRequest::Malformed));
        }
        if args.iter().any(|arg| arg == "--version") {
            return Self::Version;
        }
        Self::Gui
    }
}

/// Also `--elevated-helper=...`.
fn names_helper(arg: &OsStr) -> bool {
    arg.as_encoded_bytes().starts_with(HELPER_OPTION.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(args: &[&str]) -> Mode {
        Mode::new(args.iter().map(OsString::from))
    }

    #[test]
    fn unknown_arguments_open_the_window() {
        for args in [
            &[][..],
            &["--remote-debugging-port=9222", "--disable-gpu"],
            &["C:\\some file.txt", "version", "--versions", ""],
        ] {
            assert_eq!(mode(args), Mode::Gui, "{args:?}");
        }
    }

    /// A lone surrogate: a file name that is not valid UTF-16.
    #[cfg(windows)]
    #[test]
    fn arguments_that_are_not_text() {
        use std::os::windows::ffi::OsStringExt;
        let args = [OsString::from_wide(&[0xD800, 0x41])];
        assert_eq!(Mode::new(args.into_iter()), Mode::Gui);
    }

    #[test]
    fn version_among_other_arguments() {
        for args in [&["--version"][..], &["--disable-gpu", "--version"]] {
            assert_eq!(mode(args), Mode::Version, "{args:?}");
        }
    }

    #[test]
    fn the_helper_never_becomes_a_window() {
        let run = HelperRequest::Run {
            task_file: "a b.json".into(),
            pipe: "p".to_owned(),
        };
        let good = mode(&["--elevated-helper", "a b.json", "--pipe", "p"]);
        assert_eq!(good, Mode::ElevatedHelper(run));
        for args in [
            &["--elevated-helper"][..],
            &["--elevated-helper", "--version"],
            &["--version", "--elevated-helper"],
            &["--elevated-helper=a.json", "--pipe", "p"],
            &[
                "--elevated-helper",
                "a.json",
                "--pipe",
                "p",
                "--disable-gpu",
            ],
            &[
                "--disable-gpu",
                "--elevated-helper",
                "a.json",
                "--pipe",
                "p",
            ],
        ] {
            let malformed = Mode::ElevatedHelper(HelperRequest::Malformed);
            assert_eq!(mode(args), malformed, "{args:?}");
        }
    }
}
