//! SaveKeeper GUI: a thin layer over `sk-engine` (SPEC-11).

mod app;
#[cfg(test)]
mod bindings;
mod commands;
mod error;
mod events;
mod jobs;
mod journal;
mod links;
mod progress;
mod selection;
mod state;
#[cfg(test)]
mod test_report;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    match app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
