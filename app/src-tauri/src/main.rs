//! SaveKeeper GUI: a thin layer over `sk-engine` (SPEC-11).
//!
//! A release has no console. A debug build keeps it: errors are also printed.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod args;
mod backup_result;
#[cfg(test)]
mod bindings;
mod closing;
mod commands;
mod error;
mod events;
mod explorer;
mod folders;
mod jobs;
mod journal;
mod leftovers;
mod links;
mod open_report;
mod progress;
mod restore;
mod selection;
mod settings;
mod state;
mod taskbar;
#[cfg(test)]
mod test_backup;
#[cfg(test)]
mod test_report;
#[cfg(test)]
mod test_state;
mod webview2;
mod window;
mod window_fit;

use std::io::Write;
use std::process::ExitCode;

use sk_core::config::DataDir;
use sk_core::env::{EnvError, Environment};
use sk_core::logging::{self, LogGuard};
use sk_core::version;

use args::Mode;
use error::CmdError;
use webview2::{Lang, Webview};

fn main() -> ExitCode {
    match Mode::new(std::env::args_os().skip(1)) {
        Mode::Version => {
            // Not `println!`: it panics if nobody reads the output.
            let _ = writeln!(std::io::stdout(), "{}", version::full());
            ExitCode::SUCCESS
        }
        Mode::ElevatedHelper(request) => request.run(),
        Mode::Gui => gui(),
    }
}

/// The program with its window. Exit codes: 0 after the window is closed, another one if it
/// could not be opened (1, or 101 after a panic inside Tauri).
fn gui() -> ExitCode {
    let user = Environment::detect_user();
    // Until the end: without the guard nothing gets into the file.
    let _log = match start_log(state::data_dir(), &user) {
        Ok(guard) => Some(guard),
        Err(error) => {
            complain(&format!("warning: no log: {error}"));
            None
        }
    };
    let lang = user.map_or(Lang::En, |env| Lang::new(&env.os.ui_language));
    match webview2::ensure_available() {
        Ok(Webview::Current) => {}
        Ok(Webview::Old { version }) => {
            tracing::warn!(version, "WebView2 is old");
            webview2::show_old_dialog(&version, lang);
        }
        Err(missing) => {
            tracing::error!(reason = missing.reason, "WebView2 is missing");
            webview2::show_missing_dialog(lang);
            return ExitCode::FAILURE;
        }
    }
    app::run(lang).unwrap_or_else(|error| {
        tracing::error!(%error, "the program could not start");
        complain(&format!("error: {error}"));
        ExitCode::FAILURE
    })
}

/// For the console of a debug build. Not `eprintln!`: it panics if nobody reads the output.
fn complain(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

/// Logging to the data folder, panics included: a release has no console for them. The
/// program works without it too.
fn start_log(
    data_dir: Result<DataDir, CmdError>,
    user: &Result<Environment, EnvError>,
) -> Result<LogGuard, String> {
    let data = data_dir.map_err(|error| format!("{}: {:?}", error.code, error.args))?;
    let env = user.as_ref().map_err(ToString::to_string)?;
    let logs = data.logs();
    let guard = logging::init(&logs, env, None).map_err(|error| error.to_string())?;
    logging::log_panics(&logs, env);
    Ok(guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The good case installs a global subscriber: see `panics_go_to_the_log`.
    #[test]
    fn no_log_is_not_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("savekeeper-data");
        std::fs::write(&file, "").unwrap();
        let data = DataDir {
            root: file,
            config_path: dir.path().join("config.json"),
            portable: true,
        };
        let user = Ok(Environment::fake(dir.path()));
        let error = start_log(Ok(data.clone()), &user).unwrap_err();
        assert!(error.starts_with("log file: "), "{error}");
        let error = start_log(Err(CmdError::new("no_data_dir")), &user).unwrap_err();
        assert!(error.starts_with("no_data_dir"), "{error}");
        assert!(start_log(Ok(data), &Err(EnvError::MissingHome)).is_err());
    }

    /// The log and the hook are one for the whole process, so the test starts itself again.
    #[test]
    fn panics_go_to_the_log() {
        const DIR: &str = "SK_TEST_PANIC_DIR";
        if let Some(root) = std::env::var_os(DIR) {
            let root = std::path::PathBuf::from(root);
            let mut user = Environment::fake(&root);
            user.user_name = "maxim".to_owned();
            let data = DataDir {
                config_path: root.join("config.json"),
                root,
                portable: true,
            };
            let _log = start_log(Ok(data), &Ok(user)).unwrap();
            let job = std::thread::spawn(|| panic!("broken job of maxim"));
            assert!(job.join().is_err());
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::panics_go_to_the_log"])
            .env(DIR, dir.path())
            .env_remove("SK_LOG")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let text: String = std::fs::read_dir(dir.path().join("logs"))
            .unwrap()
            .map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap())
            .collect();
        assert!(text.contains("SaveKeeper started"), "{text}");
        assert!(
            text.contains("ERROR panic: broken job of <redacted> location="),
            "{text}"
        );
    }
}
