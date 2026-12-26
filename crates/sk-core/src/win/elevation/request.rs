//! The command line of the helper: `--elevated-helper <task.json> --pipe <name>`.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use super::{helper_main, EXIT_REFUSED};

/// The first argument of a program started as the helper.
pub const HELPER_OPTION: &str = "--elevated-helper";

/// What a command line that begins with [`HELPER_OPTION`] asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperRequest {
    /// The exact form written by [`ShellRunasBroker`](super::ShellRunasBroker).
    Run {
        /// The file with the task.
        task_file: PathBuf,
        /// Name of the pipe without `\\.\pipe\`.
        pipe: String,
    },
    /// Anything else: refused.
    Malformed,
}

impl HelperRequest {
    /// Reads the arguments after the program name. `None`: the program was not started as
    /// the helper.
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        if args.next()? != HELPER_OPTION {
            return None;
        }
        let rest: Vec<OsString> = args.take(4).collect();
        let run = match rest.as_slice() {
            [task_file, option, pipe] if option == "--pipe" => {
                pipe.to_str().map(|pipe| Self::Run {
                    task_file: task_file.into(),
                    pipe: pipe.to_owned(),
                })
            }
            _ => None,
        };
        Some(run.unwrap_or(Self::Malformed))
    }

    /// Runs the helper to its end. A malformed request ends at once with [`EXIT_REFUSED`],
    /// without a record in the log: it is not known whose log that would be.
    pub fn run(self) -> ExitCode {
        match self {
            Self::Run { task_file, pipe } => helper_main(task_file, pipe),
            Self::Malformed => ExitCode::from(EXIT_REFUSED),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Option<HelperRequest> {
        HelperRequest::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn only_the_exact_form_is_accepted() {
        assert_eq!(
            parsed(&["--elevated-helper", "a b.json", "--pipe", "p"]),
            Some(HelperRequest::Run {
                task_file: "a b.json".into(),
                pipe: "p".to_owned()
            })
        );
        for bad in [
            &["--elevated-helper"][..],
            &["--elevated-helper", "a"],
            &["--elevated-helper", "a", "--pipe"],
            &["--elevated-helper", "--pipe", "p", "a"],
            &["--elevated-helper", "a", "--pipe", "p", "x"],
        ] {
            assert_eq!(parsed(bad), Some(HelperRequest::Malformed), "{bad:?}");
        }
    }

    #[test]
    fn other_modes_are_left_alone() {
        for args in [
            &[][..],
            &["scan"],
            &["--help"],
            &["scan", "--elevated-helper", "a", "--pipe", "p"],
        ] {
            assert_eq!(parsed(args), None, "{args:?}");
        }
    }
}
