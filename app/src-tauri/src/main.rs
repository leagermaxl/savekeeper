//! SaveKeeper GUI: a thin layer over `sk-engine` (SPEC-11).

mod app;
#[cfg(test)]
mod bindings;
mod commands;
mod error;
mod links;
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
