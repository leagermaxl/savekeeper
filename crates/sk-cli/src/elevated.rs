//! The hidden mode `--elevated-helper <task.json> --pipe <name>` (SPEC-14 §4.5).
//!
//! `ShellRunasBroker` starts this program with it through UAC. It is not a command: it is
//! not in `--help`, prints nothing and does not take the single-instance lock.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use sk_core::win::elevation::{helper_main, EXIT_REFUSED};

/// Runs the helper if the first argument asks for it.
pub(crate) fn run(args: impl Iterator<Item = OsString>) -> Option<ExitCode> {
    let request = parse(args)?;
    Some(match request {
        Some((task_file, pipe)) => helper_main(task_file, pipe),
        None => ExitCode::from(EXIT_REFUSED),
    })
}

/// `None`: another mode. `Some(None)`: the helper with wrong arguments; only the exact
/// form written by the broker is accepted.
fn parse(mut args: impl Iterator<Item = OsString>) -> Option<Option<(PathBuf, String)>> {
    if args.next()? != "--elevated-helper" {
        return None;
    }
    let rest: Vec<OsString> = args.take(4).collect();
    Some(match rest.as_slice() {
        [task_file, option, pipe] if option == "--pipe" => pipe
            .to_str()
            .map(|pipe| (PathBuf::from(task_file), pipe.to_owned())),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Option<Option<(PathBuf, String)>> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn only_the_exact_form_is_accepted() {
        assert_eq!(
            parsed(&["--elevated-helper", "a b.json", "--pipe", "p"]),
            Some(Some(("a b.json".into(), "p".to_owned())))
        );
        for bad in [
            &["--elevated-helper"][..],
            &["--elevated-helper", "a"],
            &["--elevated-helper", "a", "--pipe"],
            &["--elevated-helper", "--pipe", "p", "a"],
            &["--elevated-helper", "a", "--pipe", "p", "x"],
        ] {
            assert_eq!(parsed(bad), Some(None), "{bad:?}");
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
