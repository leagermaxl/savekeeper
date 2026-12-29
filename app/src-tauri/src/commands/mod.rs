//! Tauri commands (SPEC-11 §4.1).
//!
//! The body of a command that can fail goes through [`AppState::command`], which puts the
//! error into the Journal.
//!
//! [`AppState::command`]: crate::state::AppState::command

pub mod backup;
pub mod config;
pub mod findings;
pub mod games;
pub mod jobs;
pub mod journal;
pub mod llm;
pub mod restore;
pub mod scan;
pub mod selection;
pub mod settings;
pub mod system;
pub mod window;
