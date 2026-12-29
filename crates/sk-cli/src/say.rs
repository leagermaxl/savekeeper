//! Printing that cannot end the program: `println!` panics if nobody reads the pipe any more,
//! also in the middle of a restore.

use std::io::{self, Write as _};

/// Prints a line to standard output.
pub(crate) fn out(line: &str) {
    let _ = writeln!(io::stdout().lock(), "{line}");
}

/// Prints a line to standard error.
pub(crate) fn err(line: &str) {
    let _ = writeln!(io::stderr().lock(), "{line}");
}

/// Prints a question to standard error, without a line break.
pub(crate) fn ask(text: &str) {
    let mut stderr = io::stderr().lock();
    let _ = write!(stderr, "{text}").and_then(|()| stderr.flush());
}
