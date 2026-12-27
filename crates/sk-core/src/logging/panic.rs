//! Panics in the log file (SPEC-14 T-14-15).

use std::fs::OpenOptions;
use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::{LineRedactor, FILE_PREFIX, FILE_SUFFIX};
use crate::env::Environment;

/// Makes every panic of the process one `ERROR` line in the log file of [`init`](super::init),
/// anonymized like the rest of it. The previous hook then runs as before, and the panic goes
/// on as usual. Call once, right after `init`, with the same arguments.
///
/// The line does not go through `tracing`. The log is written by a thread that may not get
/// to it before the process ends, and the panicking thread may be inside `tracing` itself,
/// where a second panic would abort the program. So `SK_LOG` does not filter it.
pub fn log_panics(logs_dir: &Path, env: &Environment) {
    let log = PanicLog {
        logs_dir: logs_dir.to_owned(),
        redactor: LineRedactor::new(env).with_escaped_paths(),
    };
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log.record(info);
        previous(info);
    }));
}

struct PanicLog {
    logs_dir: PathBuf,
    redactor: LineRedactor,
}

impl PanicLog {
    /// Must not panic: that would abort the program.
    fn record(&self, info: &PanicHookInfo<'_>) {
        let now = OffsetDateTime::now_utc();
        let location = info
            .location()
            .map(|place| format!("{}:{}", place.file(), place.line()));
        let line = self.line(
            now,
            info.payload_as_str().unwrap_or("<no text>"),
            location.as_deref().unwrap_or("<unknown>"),
            std::thread::current().name().unwrap_or("<unnamed>"),
        );
        // The same file as the writer of the log has open, also for appending. One write:
        // lines of other threads do not get inside.
        let name = format!("{FILE_PREFIX}.{}.{FILE_SUFFIX}", now.date());
        let _ = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.logs_dir.join(name))
            .and_then(|mut file| file.write_all(line.as_bytes()));
    }

    /// One line, whatever the text is: messages of `assert_eq!` have several.
    fn line(&self, now: OffsetDateTime, text: &str, location: &str, thread: &str) -> String {
        let now = now.format(&Rfc3339).unwrap_or_default();
        let line = format!("{now} ERROR panic: {text} location={location} thread={thread}")
            .replace(char::is_control, " ");
        let mut line = self.redactor.apply(&line);
        line.push('\n');
        line
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::env::KnownFolder;

    #[test]
    fn everything_in_the_line_is_anonymized() {
        let mut env = Environment::fake(Path::new(r"C:\fake"));
        env.user_name = "maxim".to_owned();
        // The folder of a profile is often not named after the user.
        env.known_folders
            .insert(KnownFolder::Home, r"C:\Users\00abc".into());
        let log = PanicLog {
            logs_dir: PathBuf::new(),
            redactor: LineRedactor::new(&env).with_escaped_paths(),
        };
        // `unwrap()` prints errors with `{:?}`, which doubles the separators.
        let text = format!(
            "maxim:\n  {:?}\r\n  C:\\Users\\00abc\\b",
            r"C:\Users\00abc\a"
        );
        assert_eq!(
            log.line(
                OffsetDateTime::UNIX_EPOCH,
                &text,
                r"C:\Users\00abc\src\x.rs:7",
                "of maxim"
            ),
            "1970-01-01T00:00:00Z ERROR panic: <redacted>:   \"{HOME}\\\\a\"    {HOME}\\b \
             location={HOME}\\src\\x.rs:7 thread=of <redacted>\n"
        );
    }
}
