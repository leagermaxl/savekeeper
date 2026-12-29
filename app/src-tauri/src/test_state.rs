//! The state of a program that has nothing to do with this computer.

use std::io;
use std::path::Path;
use std::sync::Arc;

use sk_core::config::{Config, DataDir};
use sk_core::env::Environment;
use sk_core::registry::MemRegistry;
use sk_core::win::elevation::MockBroker;
use sk_llm::{ApiKeyState, EnvStore};
use tokio::sync::OnceCell;

use crate::state::AppState;

/// The data in `dir`, the fake computer in `dir/pc`, no cloud key, no AI servers, no running programs, an empty
/// registry, no UAC prompts and an Explorer that fails.
/// The config file does not exist until something changes.
pub fn state(dir: &Path) -> AppState {
    let data = DataDir {
        root: dir.join("savekeeper-data"),
        config_path: dir.join("savekeeper.config.json"),
        portable: true,
    };
    AppState {
        program_dir: Some(dir.join("program")),
        env: OnceCell::new_with(Some(Arc::new(Environment::fake(&dir.join("pc"))))),
        secrets: |_| Box::new(EnvStore::new()),
        key_state: |_| ApiKeyState::None,
        llm_candidates: Vec::new(),
        preview_items: |_, _, _| Vec::new(),
        running_processes: Vec::new,
        adjust_backup: |backup| {
            backup
                .with_registry(Arc::new(MemRegistry::new()))
                .with_elevation(Arc::new(MockBroker::new()))
        },
        explorer: Arc::new(|_, _| Err(io::Error::other("no Explorer"))),
        ..AppState::new(Ok(data), None)
    }
}

/// [`state`] with a config.
pub fn state_with(dir: &Path, config: Config) -> AppState {
    AppState {
        config: std::sync::RwLock::new(Arc::new(config)),
        ..state(dir)
    }
}
