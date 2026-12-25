//! The passphrase of an encrypted backup (SPEC-01 §4.9, SPEC-10 §4.7): from a hidden prompt
//! or standard input, never from the command line or the environment, and never printed.

use std::future::Future;
use std::io::{self, BufRead, IsTerminal};
use std::sync::Arc;

use anyhow::{bail, Context as _};
use sk_backup::{Passphrase, MIN_PASSPHRASE_CHARS};
use sk_core::win::hidden_input::HiddenInput;
use zeroize::Zeroizing;

/// Bytes for a piped line that need no second buffer.
const USUAL_LEN: usize = 4096;

/// Asks for the passphrase; `None` if `interrupt` completes first.
pub(crate) async fn read(
    interrupt: impl Future<Output = ()>,
) -> anyhow::Result<Option<Passphrase>> {
    let console = if io::stdin().is_terminal() {
        Some(Arc::new(open_console()?))
    } else {
        None
    };
    let input = console.clone();
    let input = tokio::task::spawn_blocking(move || match input {
        Some(console) => prompt(&console),
        None => {
            let line = from_input(io::stdin().lock())?;
            if looks_replaced(&line) {
                eprintln!(
                    "warning: the passphrase has `??`. Windows PowerShell 5 replaces non-Latin \
                     characters by `?`; if you did not write them, type the passphrase in the \
                     console instead"
                );
            }
            if has_outer_space(&line) {
                eprintln!(
                    "warning: the passphrase starts or ends with a space, and the space is a \
                     part of it. `echo secret | ...` in cmd adds one at the end"
                );
            }
            Ok(Some(line))
        }
    });
    let line = tokio::select! {
        biased;
        () = interrupt => None,
        // The input that is left behind does not delay the exit: `block_on` in `main`.
        line = input => Some(line),
    };
    if let Some(console) = console {
        // The thread may wait for the line for ever and never give the echo back.
        console.restore();
    }
    let Some(line) = line else {
        return Ok(None);
    };
    let line = line.context("cannot read the passphrase")??;
    // From `&str`: a `String` with spare capacity would be copied without zeroing it.
    Ok(line.map(|line| Passphrase::from(line.as_str())))
}

fn open_console() -> anyhow::Result<HiddenInput> {
    const FAILED: &str = "the passphrase cannot be asked for in this terminal; use a console \
                          window, or send it to standard input";
    if !io::stderr().is_terminal() {
        bail!(FAILED);
    }
    HiddenInput::open().context(FAILED)
}

/// Whether the shell may have replaced characters that it could not send.
fn looks_replaced(passphrase: &str) -> bool {
    passphrase.contains("??")
}

/// Whether the shell may have added a space.
fn has_outer_space(passphrase: &str) -> bool {
    passphrase.starts_with(' ') || passphrase.ends_with(' ')
}

/// The first line of `input` without its line break.
fn from_input(mut input: impl BufRead) -> anyhow::Result<Zeroizing<String>> {
    let mut line = Zeroizing::new(Vec::with_capacity(USUAL_LEN));
    input
        .read_until(b'\n', &mut line)
        .context("cannot read the passphrase from standard input")?;
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    }
    // The error of the conversion would hold the passphrase.
    let Ok(line) = std::str::from_utf8(&line) else {
        bail!("the passphrase in standard input is not UTF-8");
    };
    if line.starts_with('\u{feff}') {
        // It would become a part of the passphrase that nobody can type.
        bail!("standard input starts with a byte order mark; send the passphrase without it");
    }
    check(line)?;
    Ok(Zeroizing::new(line.to_owned()))
}

/// Asks twice in the console; `None` after Ctrl+C.
fn prompt(console: &HiddenInput) -> anyhow::Result<Option<Zeroizing<String>>> {
    eprintln!("Without the passphrase nobody can open the backup. It is not saved anywhere.");
    ask_twice(|text| {
        eprint!("{text}");
        let line = console.read_line();
        // The line break is not shown either.
        eprintln!();
        line
    })
}

fn ask_twice(
    mut ask: impl FnMut(&str) -> io::Result<Option<Zeroizing<String>>>,
) -> anyhow::Result<Option<Zeroizing<String>>> {
    const FAILED: &str = "cannot read the passphrase";
    let text = format!("Passphrase (at least {MIN_PASSPHRASE_CHARS} characters): ");
    let Some(first) = ask(&text).context(FAILED)? else {
        return Ok(None);
    };
    check_typed(&first)?;
    let Some(second) = ask("The same passphrase again: ").context(FAILED)? else {
        return Ok(None);
    };
    if second != first {
        bail!("the passphrases are different");
    }
    Ok(Some(first))
}

/// Refuses a line that the user cannot type again for sure. Leaving characters out would
/// give a passphrase that nobody knows.
fn check_typed(passphrase: &str) -> anyhow::Result<()> {
    if passphrase
        .chars()
        .any(|c| c.is_control() || c == '\u{fffd}')
    {
        bail!(
            "the passphrase has a control character, e.g. of Tab or a Ctrl key, or one that \
             the console could not read; choose another passphrase"
        );
    }
    check(passphrase)
}

fn check(passphrase: &str) -> anyhow::Result<()> {
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        bail!("the passphrase needs at least {MIN_PASSPHRASE_CHARS} characters");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_line_break_is_removed() {
        for (input, expected) in [
            ("long enough", "long enough"),
            ("long enough\n", "long enough"),
            ("long enough\r\nmore\n", "long enough"),
            ("  long enough \t\n", "  long enough \t"),
            ("long enough\r", "long enough\r"),
            ("длинный пароль\n", "длинный пароль"),
        ] {
            assert_eq!(*from_input(input.as_bytes()).unwrap(), expected);
        }
    }

    #[test]
    fn unusable_input_is_refused_without_showing_it() {
        for (input, expected) in [
            (&b""[..], "at least 8"),
            (b"\n", "at least 8"),
            (b"secret7\n", "at least 8"),
            // Seven characters, fourteen bytes.
            ("секреты\n".as_bytes(), "at least 8"),
            (b"secret \xff long\n", "not UTF-8"),
            (b"\xef\xbb\xbfsecret long\n", "byte order mark"),
        ] {
            let error = format!("{:?}", from_input(input).unwrap_err());
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("secret") && !error.contains("секрет"));
        }
    }

    #[test]
    fn replaced_characters_are_noticed() {
        assert!(looks_replaced("abc ?????? 12"));
        assert!(!looks_replaced("who? me? yes"));
    }

    #[test]
    fn outer_spaces_are_noticed() {
        assert!(has_outer_space("secret long "));
        assert!(has_outer_space(" secret long"));
        assert!(!has_outer_space("secret long"));
    }

    fn ask(answers: &[Option<&str>]) -> (anyhow::Result<Option<String>>, usize) {
        let mut asked = 0;
        let result = ask_twice(|_| {
            asked += 1;
            Ok(answers[asked - 1].map(|line| Zeroizing::new(line.to_owned())))
        });
        let result = result.map(|line| line.map(|line| line.to_string()));
        (result, asked)
    }

    #[test]
    fn prompt_wants_the_same_twice() {
        let (result, _) = ask(&[Some("long enough"), Some("long enough")]);
        assert_eq!(result.unwrap().as_deref(), Some("long enough"));
        let (result, _) = ask(&[Some("long enough"), Some("long enouhg")]);
        let error = result.unwrap_err().to_string();
        assert_eq!(error, "the passphrases are different");
        let (result, asked) = ask(&[Some("short")]);
        assert!(result.is_err());
        assert_eq!(asked, 1);
        // Ctrl+C.
        assert_eq!(ask(&[None]).0.unwrap(), None);
        assert_eq!(ask(&[Some("long enough"), None]).0.unwrap(), None);
    }

    #[test]
    fn doubtful_characters_are_refused_not_removed() {
        for line in ["secret\tlong", "secret\u{1a}long", "secret \u{fffd} long"] {
            let error = ask(&[Some(line)]).0.unwrap_err().to_string();
            assert!(error.contains("choose another"), "{error}");
            assert!(!error.contains("secret"));
        }
        let line = Some("é ключ 😀 語");
        assert_eq!(ask(&[line, line]).0.unwrap().as_deref(), line);
    }
}
